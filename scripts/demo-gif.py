"""Puts the frames of scripts/record-demo.mjs together: docs/images/demo.gif, with a line under
each picture that says what happens.

    node scripts/record-demo.mjs
    python scripts/demo-gif.py [another file to write]        (needs Pillow: pip install pillow)
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
IMAGES = ROOT / "docs" / "images"
FRAMES = IMAGES / "frames"

# (the frame's name without its number, seconds it stays, the line under it)
STORY = [
    ("start", 2.8, "Regatta: a plan opened from an .mpp file"),
    ("critical", 3.2, "The critical path: the tasks that decide the finish date"),
    ("typing", 1.8, "The permit review takes 30 days instead of 20…"),
    ("moved", 3.4, "…and everything after it moves: the finish is now 12 August."),
    ("inspect", 3.8, "The Inspector says what decides when a task starts."),
    ("team", 3.4, "Team Planner: the Site Manager has too much work at once."),
    ("leveled", 3.4, "Level All delays two tasks, and nobody has too much."),
    ("report", 3.8, "Reports: progress, cost and the work that is left"),
]

# Lean-Link's gold and ink, as under the pictures of Catamaran.
GOLD, INK = (0xF5, 0xBC, 0x1E), (0x0D, 0x0D, 0x0D)
STRIP, TEXT_SIZE = 44, 19


def font():
    for name in ("seguisb.ttf", "segoeui.ttf", "DejaVuSans-Bold.ttf", "Arial Bold.ttf"):
        try:
            return ImageFont.truetype(name, TEXT_SIZE)
        except OSError:
            pass
    return ImageFont.load_default(TEXT_SIZE)


def frame(name):
    found = sorted(FRAMES.glob(f"??-{name}.png"))
    if not found:
        raise SystemExit(f"No frame '{name}' in {FRAMES}: run node scripts/record-demo.mjs first")
    return Image.open(found[0]).convert("RGB")


def with_line(picture, text, face):
    out = Image.new("RGB", (picture.width, picture.height + STRIP), GOLD)
    out.paste(picture, (0, 0))
    draw = ImageDraw.Draw(out)
    width = draw.textlength(text, font=face)
    draw.text(((out.width - width) / 2, picture.height + (STRIP - TEXT_SIZE) / 2 - 3), text, fill=INK, font=face)
    return out


def main():
    face = font()
    pictures = [with_line(frame(name), text, face) for name, _, text in STORY]
    # One palette for all frames, so a colour doesn't flicker from one picture to the next.
    sheet = Image.new("RGB", (pictures[0].width, pictures[0].height * len(pictures)))
    for i, p in enumerate(pictures):
        sheet.paste(p, (0, i * p.height))
    palette = sheet.quantize(colors=128, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    frames = [p.quantize(palette=palette, dither=Image.Dither.NONE) for p in pictures]
    gif = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else IMAGES / "demo.gif"
    frames[0].save(gif, save_all=True, append_images=frames[1:], duration=[int(s * 1000) for _, s, _ in STORY],
                   loop=0, optimize=False, disposal=1)
    print(f"{gif}  {gif.stat().st_size // 1024} KB, {sum(s for _, s, _ in STORY):.0f} s")


if __name__ == "__main__":
    main()
