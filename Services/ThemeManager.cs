using System.Windows;

namespace LocalDeck.Services;

/// <summary>
/// Swaps the palette resource dictionary that every dynamic brush and font
/// reference resolves against. Layout is not affected; only colours, fonts
/// light/dark and accent pairing change.
/// </summary>
public static class ThemeManager
{
    public const int Cyberpunk = 0;
    public const int Light = 1;
    public const int Amber = 2;
    public const int Count = 3;

    private static readonly string[] DictionaryNames = { "Cyberpunk", "Light", "Amber" };

    private static ResourceDictionary? _current;

    public static void Apply(int palette)
    {
        var app = Application.Current
            ?? throw new InvalidOperationException("主题资源需要在应用启动后切换。");
        var index = Math.Clamp(palette, 0, Count - 1);
        var dictionary = new ResourceDictionary
        {
            Source = new Uri($"pack://application:,,,/Themes/{DictionaryNames[index]}.xaml", UriKind.Absolute)
        };

        var merged = app.Resources.MergedDictionaries;
        if (_current is not null)
        {
            merged.Remove(_current);
        }

        merged.Add(dictionary);
        _current = dictionary;
    }
}
