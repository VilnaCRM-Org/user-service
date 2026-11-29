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
        ob_start();
        imagejpeg($image, null, 95);
        $jpeg = (string) ob_get_clean();

        $tiff = "II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00"
            . pack('v', $orientation) . "\x00\x00\x00\x00\x00\x00";
        $app1 = "Exif\x00\x00" . $tiff;

        $segment = "\xFF\xE1" . pack('n', strlen($app1) + 2) . $app1;

        return substr($jpeg, 0, 2) . $segment . substr($jpeg, 2);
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
