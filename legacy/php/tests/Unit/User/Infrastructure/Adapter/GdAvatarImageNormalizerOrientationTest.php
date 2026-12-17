<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\AvatarStorageException;
use App\User\Infrastructure\Adapter\GdAvatarImageNormalizer;
use App\User\Infrastructure\Adapter\MemoryStreamOpenTestDouble;
use PHPUnit\Framework\Attributes\DataProvider;

final class GdAvatarImageNormalizerOrientationTest extends UnitTestCase
{
    private const FIXTURES = __DIR__ . '/../../../../Fixtures/Avatar/';
    private const COLOURS = [
        'red' => [255, 0, 0],
        'green' => [0, 255, 0],
        'blue' => [0, 0, 255],
        'yellow' => [255, 255, 0],
    ];

    /**
     * EXIF orientation => [counter-clockwise rotation in degrees, flip mode or null], applied to
     * the full-size image by the reference implementation below.
     */
    private const TRANSFORMS = [
        1 => [0, null],
        2 => [0, IMG_FLIP_HORIZONTAL],
        3 => [180, null],
        4 => [0, IMG_FLIP_VERTICAL],
        5 => [90, IMG_FLIP_VERTICAL],
        6 => [270, null],
        7 => [270, IMG_FLIP_VERTICAL],
        8 => [90, null],
    ];
    private const SIZE = GdAvatarImageNormalizer::OUTPUT_SIZE;
    private const MAX_MEAN_DIFFERENCE = 7.0;

    private GdAvatarImageNormalizer $normalizer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        require_once __DIR__ . '/MemoryStreamOpenOverride.inc';
        $this->normalizer = new GdAvatarImageNormalizer(2_097_152, 4096, 16_000_000);
    }

    #[\Override]
    protected function tearDown(): void
    {
        MemoryStreamOpenTestDouble::disableFailure();
        parent::tearDown();
    }

    public function testAnOrientationThatCannotBeReadLeavesTheImageUpright(): void
    {
        MemoryStreamOpenTestDouble::enableFailure();

        $output = $this->decode($this->normalizer->normalize($this->quadrants(6)));

        $this->assertColour(self::COLOURS['red'], $output, 100, 100);
    }

    public function testExifOrientationSixIsAppliedBeforeTheCrop(): void
    {
        $output = $this->decode($this->normalizer->normalize(
            $this->fixture('photo-orientation-6.jpg')
        ));

        $this->assertColour([255, 0, 0], $output, 256, 40);
        $this->assertColour([0, 0, 255], $output, 256, 470);
    }

    #[DataProvider('orientations')]
    public function testEveryExifOrientationIsNormalisedUpright(
        int $orientation,
        string $topLeftColour
    ): void {
        $output = $this->decode($this->normalizer->normalize($this->quadrants($orientation)));

        $this->assertColour(self::COLOURS[$topLeftColour], $output, 100, 100);
    }

    /**
     * @return array<string, array{int, string}>
     */
    public static function orientations(): array
    {
        return [
            'upright' => [1, 'red'],
            'mirrored' => [2, 'green'],
            'upside down' => [3, 'yellow'],
            'flipped' => [4, 'blue'],
            'transposed' => [5, 'red'],
            'rotated clockwise' => [6, 'blue'],
            'transversed' => [7, 'yellow'],
            'rotated counter-clockwise' => [8, 'green'],
        ];
    }

    #[DataProvider('nonSquareShapes')]
    public function testNonSquareImagesAreCroppedAfterTheOrientationIsApplied(
        int $width,
        int $height,
        int $orientation
    ): void {
        $jpeg = $this->gradient($width, $height, $orientation);

        $output = $this->decode($this->normalizer->normalize($jpeg));
        $reference = $this->fullSizeReference($jpeg, $orientation);

        $this->assertLessThan(self::MAX_MEAN_DIFFERENCE, $this->worstChannelDifference(
            $output,
            $reference
        ));
    }

    /**
     * Odd and even size differences, landscape and portrait, for every orientation.
     *
     * @return iterable<string, array{int, int, int}>
     */
    public static function nonSquareShapes(): iterable
    {
        foreach ([[81, 48], [80, 47], [48, 81], [47, 80]] as [$width, $height]) {
            foreach (array_keys(self::TRANSFORMS) as $orientation) {
                yield sprintf('%dx%d orientation %d', $width, $height, $orientation) => [
                    $width,
                    $height,
                    $orientation,
                ];
            }
        }
    }

    #[DataProvider('failedEncodings')]
    public function testAFailedWebpEncodingIsReportedAsAStorageFailure(
        bool $written,
        string|false $output
    ): void {
        $method = new \ReflectionMethod($this->normalizer, 'assertEncoded');

        $this->expectException(AvatarStorageException::class);

        $method->invoke($this->normalizer, $written, $output);
    }

    /**
     * @return array<string, array{bool, string|false}>
     */
    public static function failedEncodings(): array
    {
        return [
            'encoder returned false' => [false, 'bytes'],
            'no output buffer' => [true, false],
            'empty output' => [true, ''],
        ];
    }

    /**
     * @param array{int, int, int} $expected
     */
    private function assertColour(array $expected, \GdImage $image, int $x, int $y): void
    {
        $actual = $this->rgb(imagecolorat($image, $x, $y));

        foreach ($expected as $index => $channel) {
            $this->assertEqualsWithDelta($channel, $actual[$index], 40);
        }
    }

    private function decode(string $webp): \GdImage
    {
        $image = imagecreatefromstring($webp);
        $this->assertInstanceOf(\GdImage::class, $image);

        return $image;
    }

    /**
     * A 64x64 JPEG with red, green, blue and yellow top-left, top-right, bottom-left and
     * bottom-right quadrants, tagged with the given EXIF orientation.
     */
    private function quadrants(int $orientation): string
    {
        $image = imagecreatetruecolor(64, 64);
        $origins = ['red' => [0, 0], 'green' => [32, 0], 'blue' => [0, 32], 'yellow' => [32, 32]];
        foreach ($origins as $name => [$x, $y]) {
            [$r, $g, $b] = self::COLOURS[$name];
            $colour = (int) imagecolorallocate($image, $r, $g, $b);
            imagefilledrectangle($image, $x, $y, $x + 31, $y + 31, $colour);
        }

        return $this->withOrientation($image, $orientation);
    }

    /**
     * Red grows with x and green with y, so any shifted crop changes the pixels noticeably.
     */
    private function gradient(int $width, int $height, int $orientation): string
    {
        $image = imagecreatetruecolor($width, $height);
        for ($x = 0; $x < $width; ++$x) {
            for ($y = 0; $y < $height; ++$y) {
                $colour = (int) imagecolorallocate(
                    $image,
                    intdiv($x * 255, $width - 1),
                    intdiv($y * 255, $height - 1),
                    0
                );
                imagesetpixel($image, $x, $y, $colour);
            }
        }

        return $this->withOrientation($image, $orientation);
    }

    private function withOrientation(\GdImage $image, int $orientation): string
    {
        ob_start();
        imagejpeg($image, null, 100);
        $jpeg = (string) ob_get_clean();

        $tiff = "II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00"
            . pack('v', $orientation) . "\x00\x00\x00\x00\x00\x00";
        $app1 = "Exif\x00\x00" . $tiff;

        $segment = "\xFF\xE1" . pack('n', strlen($app1) + 2) . $app1;

        return substr($jpeg, 0, 2) . $segment . substr($jpeg, 2);
    }

    /**
     * The straightforward algorithm: rotate or flip the whole image, then crop and resize it.
     */
    private function fullSizeReference(string $jpeg, int $orientation): \GdImage
    {
        return $this->centredSquare($this->oriented($jpeg, $orientation));
    }

    private function oriented(string $jpeg, int $orientation): \GdImage
    {
        [$angle, $flip] = self::TRANSFORMS[$orientation];
        $image = $this->decode($jpeg);
        if ($angle !== 0) {
            $image = $this->decodeRotated($image, $angle);
        }
        if ($flip !== null) {
            imageflip($image, $flip);
        }

        return $image;
    }

    private function centredSquare(\GdImage $image): \GdImage
    {
        $width = imagesx($image);
        $height = imagesy($image);
        $side = min($width, $height);
        $target = imagecreatetruecolor(self::SIZE, self::SIZE);
        imagecopyresampled(
            $target,
            $image,
            0,
            0,
            intdiv($width - $side, 2),
            intdiv($height - $side, 2),
            self::SIZE,
            self::SIZE,
            $side,
            $side
        );

        return $target;
    }

    private function decodeRotated(\GdImage $image, int $angle): \GdImage
    {
        $rotated = imagerotate($image, $angle, 0);
        $this->assertInstanceOf(\GdImage::class, $rotated);

        return $rotated;
    }

    private function worstChannelDifference(\GdImage $actual, \GdImage $expected): float
    {
        $sums = [0, 0, 0];
        $samples = 0;
        for ($x = 0; $x < self::SIZE; $x += 8) {
            for ($y = 0; $y < self::SIZE; $y += 8) {
                $a = $this->rgb(imagecolorat($actual, $x, $y));
                $b = $this->rgb(imagecolorat($expected, $x, $y));
                foreach ($a as $channel => $value) {
                    $sums[$channel] += abs($value - $b[$channel]);
                }
                ++$samples;
            }
        }

        return max($sums) / $samples;
    }

    /**
     * @return array{int, int, int}
     */
    private function rgb(int $color): array
    {
        return [($color >> 16) & 0xFF, ($color >> 8) & 0xFF, $color & 0xFF];
    }

    private function fixture(string $name): string
    {
        return (string) file_get_contents(self::FIXTURES . $name);
    }
}
