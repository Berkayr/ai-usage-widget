"""Compare a stable widget region with two calibrated synthetic quota states."""


def widget_pixels(frame, expected, previous, region):
    x, y, width, height = region
    if (frame.size != expected.size or frame.size != previous.size or
            min(x, y) < 0 or min(width, height) <= 0 or
            x + width > frame.width or y + height > frame.height):
        return 'invalid geometry'
    box = (x, y, x + width, y + height)
    actual, target, stale = (im.crop(box).convert('RGB')
                            for im in (frame, expected, previous))
    if target == stale or target.getcolors(1) is not None or stale.getcolors(1) is not None:
        return 'invalid reference'
    if actual == target:
        return 'pass'
    if actual == stale:
        return 'stale frame'
    if actual.getbbox() is None:
        return 'black region'
    return 'unrecognized frame'


def capture_pixels(directory, expected, previous, region):
    from pathlib import Path
    import subprocess
    import tempfile

    try:
        from PIL import Image

        with tempfile.TemporaryDirectory() as tmp:
            shot = Path(tmp) / 'frame.png'
            subprocess.run(['spectacle', '-b', '-n', '-f', '-o', str(shot)],
                           check=True, timeout=5, capture_output=True)
            with (Image.open(shot) as frame, Image.open(directory / f'{expected}.png') as target,
                  Image.open(directory / f'{previous}.png') as stale):
                return widget_pixels(frame, target, stale, region)
    except (ImportError, OSError, subprocess.SubprocessError) as error:
        return f'invalid capture ({type(error).__name__})'
