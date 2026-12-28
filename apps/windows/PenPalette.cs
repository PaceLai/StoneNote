namespace StoneNote;

// Session-only UI preferences. Each pen keeps a concrete RGB value even if
// the user later replaces the swatch from which it was picked.
internal sealed class PenPalette
{
    internal readonly record struct Paint(int Rgb, int Percent)
    {
        internal int Alpha => (Percent * 255 + 50) / 100;
    }

    internal static readonly (string Name, int Rgb)[] Common =
    [
        ("墨黑", 0x171C24), ("蓝", 0x235AD6), ("红", 0xD53442), ("绿", 0x008461),
        ("黄", 0xFFE000), ("紫", 0x774ACB), ("橙", 0xEB761D), ("粉", 0xDB418A)
    ];

    private readonly int?[] custom = new int?[8];
    private readonly Paint[] pens = [new(Common[0].Rgb, 100), new(Common[4].Rgb, 65)];
    internal bool Marker { get; set; }
    private int Index => Marker ? 1 : 0;
    internal Paint Current => pens[Index];
    internal int SlotCount => custom.Length;
    internal int? Slot(int index) => custom[index];
    internal void Select(int rgb) => pens[Index] = Current with { Rgb = rgb };
    internal void SetOpacity(int percent) => pens[Index] = Current with { Percent = percent };

    internal void Save(int index, int rgb)
    {
        custom[index] = rgb;
        Select(rgb);
    }
}
