<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\InvalidAvatarException;
use App\User\Infrastructure\Adapter\GdAvatarImageNormalizer;

final class GdAvatarImageNormalizerPixelsTest extends UnitTestCase
{
    private const LAST = GdAvatarImageNormalizer::OUTPUT_SIZE - 1;
    private const CORNERS = [[0, 0], [self::LAST, 0], [0, self::LAST], [self::LAST, self::LAST]];
    private const OPAQUE = 0;
    private const TRANSPARENT = 127;

    private GdAvatarImageNormalizer $normalizer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        require_once __DIR__ . '/MemoryStreamOpenOverride.inc';
        $this->normalizer = new GdAvatarImageNormalizer(2_097_152, 4096, 16_000_000);
    }

    public function testFullyTransparentPngStaysTransparent(): void
    {
        $output = $this->normalize($this->canvas(64, 64, 0, 0, 0, self::TRANSPARENT));

        foreach ([[0, 0], [256, 256], [self::LAST, self::LAST]] as [$x, $y]) {
            $this->assertSame(self::TRANSPARENT, $this->alpha($output, $x, $y));
        }
    }

    public function testOpaqueAndTransparentAreasKeepTheirOwnAlpha(): void
    {
        $source = $this->canvas(64, 64, 255, 0, 0, self::OPAQUE);
        imagefilledrectangle($source, 32, 0, 63, 63, $this->transparent($source));

        $output = $this->normalize($source);

        $this->assertSame(self::OPAQUE, $this->alpha($output, 50, 256));
        $this->assertSame(self::TRANSPARENT, $this->alpha($output, 460, 256));
    }

    public function testTheCropCoversEveryPixelOfTheOutput(): void
    {
        $output = $this->normalize($this->canvas(64, 64, 0, 255, 0, self::OPAQUE));

        foreach (self::CORNERS as [$x, $y]) {
            $this->assertSame(self::OPAQUE, $this->alpha($output, $x, $y));
            $this->assertSame(255, ($this->pixel($output, $x, $y) >> 8) & 0xFF);
        }
    }

    public function testWideImagesAreCroppedAroundTheirHorizontalCentre(): void
    {
        $source = $this->canvas(120, 40, 255, 0, 0, self::OPAQUE);
        imagefilledrectangle($source, 40, 0, 79, 39, $this->colour($source, 0, 0, 255));

        $this->assertAllCornersAreBlue($this->normalize($source));
    }

    public function testTallImagesAreCroppedAroundTheirVerticalCentre(): void
    {
        $source = $this->canvas(40, 120, 255, 0, 0, self::OPAQUE);
        imagefilledrectangle($source, 0, 40, 39, 79, $this->colour($source, 0, 0, 255));

        $this->assertAllCornersAreBlue($this->normalize($source));
    }

    public function testGdWarningsAreSwallowedInsteadOfReachingTheErrorHandlers(): void
    {
        $truncated = substr((string) file_get_contents($this->fixture()), 0, 600);
        error_clear_last();

        try {
            $this->normalizer->normalize($truncated);
            $this->fail('Expected InvalidAvatarException was not thrown');
        } catch (InvalidAvatarException $exception) {
            $this->assertNull(error_get_last());
        }
    }

    private function assertAllCornersAreBlue(\GdImage $output): void
    {
        foreach (self::CORNERS as [$x, $y]) {
            $this->assertSame(255, $this->pixel($output, $x, $y) & 0xFF);
            $this->assertSame(0, ($this->pixel($output, $x, $y) >> 16) & 0xFF);
        }
    }

    private function fixture(): string
    {
        return __DIR__ . '/../../../../Fixtures/Avatar/photo.jpg';
    }

    private function normalize(\GdImage $source): \GdImage
    {
        ob_start();
        imagepng($source);
        $output = imagecreatefromstring($this->normalizer->normalize((string) ob_get_clean()));
        $this->assertInstanceOf(\GdImage::class, $output);

        return $output;
    }

    private function canvas(int $width, int $height, int $r, int $g, int $b, int $alpha): \GdImage
    {
        $image = imagecreatetruecolor($width, $height);
        imagealphablending($image, false);
        imagesavealpha($image, true);
        imagefill($image, 0, 0, (int) imagecolorallocatealpha($image, $r, $g, $b, $alpha));

        return $image;
    }

    private function colour(\GdImage $image, int $r, int $g, int $b): int
    {
        return (int) imagecolorallocate($image, $r, $g, $b);
    }

    private function transparent(\GdImage $image): int
    {
        return (int) imagecolorallocatealpha($image, 0, 0, 0, self::TRANSPARENT);
    }

    private function pixel(\GdImage $image, int $x, int $y): int
    {
        return imagecolorat($image, $x, $y);
    }

    private function alpha(\GdImage $image, int $x, int $y): int
    {
        return ($this->pixel($image, $x, $y) >> 24) & 0x7F;
    }
}
