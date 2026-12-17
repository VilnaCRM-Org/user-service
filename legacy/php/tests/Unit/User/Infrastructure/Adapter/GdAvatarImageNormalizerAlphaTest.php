<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Infrastructure\Adapter\GdAvatarImageNormalizer;

final class GdAvatarImageNormalizerAlphaTest extends UnitTestCase
{
    private const MAX_BYTES = 2_097_152;
    private const MAX_DIMENSION = 4096;
    private const MAX_PIXELS = 16_000_000;

    private GdAvatarImageNormalizer $normalizer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        require_once __DIR__ . '/MemoryStreamOpenOverride.inc';
        $this->normalizer = new GdAvatarImageNormalizer(
            self::MAX_BYTES,
            self::MAX_DIMENSION,
            self::MAX_PIXELS
        );
    }

    public function testTransparencyOfAPngIsKept(): void
    {
        $output = imagecreatefromstring(
            $this->normalizer->normalize($this->halfTransparentPng())
        );

        $this->assertInstanceOf(\GdImage::class, $output);
        $this->assertSame(127, $this->alphaAt($output, 20, 256));
        $this->assertSame(0, $this->alphaAt($output, 490, 256));
    }

    /**
     * WebP keeps alpha even without the save-alpha flag, but a PNG does not, so the flag of the
     * working image is observed by encoding it as a PNG.
     */
    public function testTheWorkingImageIsFlaggedToKeepItsAlphaChannel(): void
    {
        $source = imagecreatefromstring($this->halfTransparentPng());
        $this->assertInstanceOf(\GdImage::class, $source);
        $method = new \ReflectionMethod($this->normalizer, 'resizeToSquare');

        $square = $method->invoke($this->normalizer, $source, [null, null]);
        $this->assertInstanceOf(\GdImage::class, $square);
        ob_start();
        imagepng($square);
        $reloaded = imagecreatefromstring((string) ob_get_clean());

        $this->assertInstanceOf(\GdImage::class, $reloaded);
        $this->assertSame(127, $this->alphaAt($reloaded, 20, 256));
    }

    private function halfTransparentPng(): string
    {
        $image = imagecreatetruecolor(64, 64);
        imagealphablending($image, false);
        imagesavealpha($image, true);
        imagefill($image, 0, 0, (int) imagecolorallocatealpha($image, 0, 0, 0, 127));
        imagefilledrectangle($image, 32, 0, 63, 63, (int) imagecolorallocate($image, 255, 0, 0));
        ob_start();
        imagepng($image);

        return (string) ob_get_clean();
    }

    private function alphaAt(\GdImage $image, int $x, int $y): int
    {
        return (imagecolorat($image, $x, $y) >> 24) & 0x7F;
    }
}
