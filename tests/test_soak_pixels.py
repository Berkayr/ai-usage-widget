import unittest

try:
    from PIL import Image
except ImportError:
    Image = None

from scripts.soak_pixels import widget_pixels


@unittest.skipUnless(Image, 'Pillow required for the optional KWin pixel check')
class WidgetPixelsTests(unittest.TestCase):
    def setUp(self):
        self.target = Image.new('RGB', (6, 4))
        self.previous = self.target.copy()
        self.target.putpixel((2, 1), (255, 200, 10))
        self.previous.putpixel((3, 2), (255, 200, 10))
        self.region = (2, 1, 2, 2)

    def check(self, frame):
        return widget_pixels(frame, self.target, self.previous, self.region)

    def test_current_stale_black_and_obscured(self):
        frame = self.target.copy()
        frame.putpixel((0, 0), (222, 222, 222))
        self.assertEqual(self.check(frame), 'pass')
        self.assertEqual(self.check(self.previous), 'stale frame')
        self.assertEqual(self.check(Image.new('RGB', frame.size)), 'black region')
        self.assertEqual(self.check(Image.new('RGB', frame.size, 'white')), 'unrecognized frame')

    def test_invalid_captures_and_references(self):
        self.assertEqual(self.check(Image.new('RGB', (1, 1))), 'invalid geometry')
        self.region = (5, 1, 2, 2)
        self.assertEqual(self.check(self.target), 'invalid geometry')
        self.region = (0, 0, 2, 1)
        self.assertEqual(self.check(self.target), 'invalid reference')
