import io
import struct
import unittest

from pixels import compare


def frame(step, scale, width, height, pixels):
    return struct.pack("<4sIIII", b"LPX1", step, scale, width, height) + pixels


class PixelComparison(unittest.TestCase):
    def test_every_pixel_at_both_scales(self):
        sizes = []
        for scale in (1, 2):
            width, height = 3 * scale, 37 * scale
            pixels = bytes(range(4)) * (width * height)
            stream = b"".join(frame(i, scale, width, height, pixels) for i in range(2))
            self.assertEqual(compare(io.BytesIO(stream), io.BytesIO(stream), 2, scale, sizes),
                             {"status": "equal", "steps": 2})
            changed = stream[:-1] + b"\x04"
            diff = compare(io.BytesIO(stream), io.BytesIO(changed), 2, scale, [])
            self.assertEqual((diff["step"], diff["x"], diff["y"]), (1, width - 1, height - 1))
            self.assertEqual((diff["swiftRGBA"], diff["rustRGBA"]), ([0, 1, 2, 3], [0, 1, 2, 4]))

    def test_incomplete_and_mislabeled_captures(self):
        shot = frame(0, 1, 2, 1, bytes(8))
        for bad in (b"", shot[:-1], shot + b"x", frame(1, 1, 2, 1, bytes(8)),
                    frame(0, 2, 2, 1, bytes(8)), frame(0, 1, 0, 1, b"")):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                compare(io.BytesIO(shot), io.BytesIO(bad), 1, 1, [])
        wrong_size = frame(0, 2, 2, 1, bytes(8))
        with self.assertRaises(ValueError):
            compare(io.BytesIO(wrong_size), io.BytesIO(wrong_size), 1, 2, [(2, 1)])
