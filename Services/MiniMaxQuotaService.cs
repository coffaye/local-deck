using System.Globalization;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;

namespace LocalDeck.Services;

public sealed record MiniMaxQuotaWindow(
    int RemainingPercent,
    int? TotalCount,
    int? RemainingCount,
    long? ResetsAt,
    string Label);

public sealed record MiniMaxQuotaResult(
    MiniMaxQuotaWindow? FiveHour,
    MiniMaxQuotaWindow? Weekly,
    string? PlanName,
    string Source,
    DateTimeOffset ObservedAt);

public sealed class MiniMaxQuotaException : Exception
{
    public MiniMaxQuotaException(string message) : base(message)
    {
    }
}

/// <summary>
/// Read-only MiniMax M Plan quota reader. Uses the same public
/// GET /v1/token_plan/remains endpoint documented by MiniMax's M Plan FAQ.
/// </summary>
public sealed class MiniMaxQuotaService
{
    public const string DefaultQueryUrl = "https://www.minimax.cn/v1/token_plan/remains";

    private static readonly HttpClient Http = new()
    {
        Timeout = TimeSpan.FromSeconds(20)
    };

    public async Task<MiniMaxQuotaResult> GetQuotaAsync(
        string apiKey, string? queryUrl, CancellationToken cancellationToken = default)
    {
        if (string.IsNullOrWhiteSpace(apiKey))
        {
            throw new MiniMaxQuotaException("未配置 MiniMax M Plan 订阅 Key");
        }

        var url = string.IsNullOrWhiteSpace(queryUrl) ? DefaultQueryUrl : queryUrl.Trim();
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) ||
            (uri.Scheme != Uri.UriSchemeHttp && uri.Scheme != Uri.UriSchemeHttps))
        {
            throw new MiniMaxQuotaException("MiniMax 查询地址无效");
        }

        using var attemptCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        attemptCts.CancelAfter(TimeSpan.FromSeconds(15));

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, uri);
            request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", apiKey.Trim());
            request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));
            request.Headers.TryAddWithoutValidation("User-Agent", "LocalDeck/1.9.1");

            using var response = await Http.SendAsync(
                request, HttpCompletionOption.ResponseContentRead, attemptCts.Token);

            if (response.StatusCode is HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden)
            {
                throw new MiniMaxQuotaException("MiniMax Key 无效或没有 M Plan 权限");
            }

            if (!response.IsSuccessStatusCode)
            {
                throw new MiniMaxQuotaException($"MiniMax 查询失败（{(int)response.StatusCode}）");
            }

            var payload = await response.Content.ReadAsStringAsync(attemptCts.Token);
            using var document = JsonDocument.Parse(payload);
            return ParseQuota(document.RootElement, DateTimeOffset.Now, url);
        }
        catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested)
        {
            throw new MiniMaxQuotaException("MiniMax 查询超时");
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (JsonException)
        {
            throw new MiniMaxQuotaException("MiniMax 返回了无法识别的数据");
        }
        catch (MiniMaxQuotaException)
        {
            throw;
        }
        catch (Exception ex)
        {
            throw new MiniMaxQuotaException($"MiniMax 查询失败：{ex.GetType().Name}");
        }
    }

    public static MiniMaxQuotaResult ParseQuota(JsonElement root, DateTimeOffset observedAt, string source)
    {
        if (root.ValueKind != JsonValueKind.Object)
        {
            throw new MiniMaxQuotaException("MiniMax 返回格式不正确");
        }

        if (root.TryGetProperty("base_resp", out var baseResp) &&
            baseResp.ValueKind == JsonValueKind.Object)
        {
            var code = GetInt(baseResp, "status_code");
            if (code is not null and not 0)
            {
                var message = GetString(baseResp, "status_msg");
                throw new MiniMaxQuotaException(string.IsNullOrWhiteSpace(message)
                    ? "MiniMax 返回错误，请检查 M Plan 订阅 Key"
                    : $"MiniMax：{message}");
            }
        }

        if (!root.TryGetProperty("model_remains", out var models) &&
            root.TryGetProperty("data", out var data) &&
            data.ValueKind == JsonValueKind.Object)
        {
            root = data;
            root.TryGetProperty("model_remains", out models);
        }

        if (models.ValueKind != JsonValueKind.Array)
        {
            throw new MiniMaxQuotaException("MiniMax 返回中没有 M Plan 额度");
        }

        var model = SelectModel(models);
        if (model is null)
        {
            throw new MiniMaxQuotaException("MiniMax 返回中没有可用的 M Plan 额度");
        }

        var fiveHour = ParseWindow(model.Value, "current_interval_", "5 小时", 300);
        var weekly = ParseWindow(model.Value, "current_weekly_", "7 天", 10080);
        if (fiveHour is null && weekly is null)
        {
            throw new MiniMaxQuotaException("MiniMax 返回中没有可用的额度窗口");
        }

        var plan = GetString(root, "current_subscribe_title") ??
                   GetString(root, "plan_name") ??
                   GetString(root, "plan") ??
                   GetString(model.Value, "current_subscribe_title") ??
                   GetString(model.Value, "plan_name") ??
                   GetString(model.Value, "plan");

        return new MiniMaxQuotaResult(fiveHour, weekly, plan, source, observedAt);
    }

    private static JsonElement? SelectModel(JsonElement models)
    {
        JsonElement? first = null;
        foreach (var item in models.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.Object) continue;
            first ??= item;
            var name = GetString(item, "model_name");
            if (string.Equals(name, "general", StringComparison.OrdinalIgnoreCase))
            {
                return item;
            }
        }

        return first;
    }

    private static MiniMaxQuotaWindow? ParseWindow(JsonElement model, string prefix, string label, int minutes)
    {
        var total = GetInt(model, prefix + "total_count");
        var remaining = GetInt(model, prefix + "usage_count");
        if (remaining is null)
        {
            remaining = GetInt(model, prefix + "remaining_count") ??
                        GetInt(model, prefix + "remains_count");
        }

        var percent = GetInt(model, prefix + "remaining_percent");
        if (percent is null && total is > 0 && remaining is not null)
        {
            percent = (int)Math.Round(remaining.Value * 100.0 / total.Value,
                MidpointRounding.AwayFromZero);
        }

        if (percent is null && total is <= 0)
        {
            return null;
        }

        if (percent is null)
        {
            return null;
        }

        var reset = ParseResetSeconds(GetInt64(model, prefix == "current_interval_" ? "end_time" : "weekly_end_time"));
        return new MiniMaxQuotaWindow(Math.Clamp(percent.Value, 0, 100), total, remaining, reset, label);
    }

    private static long? ParseResetSeconds(long? value)
    {
        if (value is null or <= 0) return null;
        return value.Value > 1_000_000_000_000L ? value.Value / 1000L : value.Value;
    }

    private static int? GetInt(JsonElement obj, string name)
    {
        if (!obj.TryGetProperty(name, out var value)) return null;
        if (value.ValueKind == JsonValueKind.Number && value.TryGetInt32(out var n)) return n;
        if (value.ValueKind == JsonValueKind.String &&
            int.TryParse(value.GetString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
        {
            return parsed;
        }
        return null;
    }

    private static long? GetInt64(JsonElement obj, string name)
    {
        if (!obj.TryGetProperty(name, out var value)) return null;
        if (value.ValueKind == JsonValueKind.Number && value.TryGetInt64(out var n)) return n;
        if (value.ValueKind == JsonValueKind.String &&
            long.TryParse(value.GetString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
        {
            return parsed;
        }
        return null;
    }

    private static string? GetString(JsonElement obj, string name) =>
        obj.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
