<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Infrastructure\Adapter\GdAvatarImageNormalizer;
use PHPUnit\Framework\Attributes\DataProvider;

/**
 * The orientation tests compare whole images with a tolerance, so a one-pixel shift of the
 * crop goes unnoticed there. These cases check the crop square exactly, on sizes whose
 * difference is odd, where every orientation gives a different square from the upright one.
 */
final class GdAvatarImageNormalizerCropTest extends UnitTestCase
{
    /**
     * @param array{int|null, int|null} $transform
     * @param array{int, int, int} $expected
     */
    #[DataProvider('crops')]
    public function testTheCropSquareIsCentredInTheUprightImage(
        int $width,
        int $height,
        array $transform,
        array $expected
    ): void {
        $normalizer = new GdAvatarImageNormalizer(2_097_152, 4096, 16_000_000);
        $method = new \ReflectionMethod($normalizer, 'squareInSource');

        $this->assertSame($expected, $method->invoke($normalizer, $width, $height, $transform));
    }

    /**
     * @return array<string, array{int, int, array{int|null, int|null}, array{int, int, int}}>
     */
    public static function crops(): array
    {
        return [
            'upright landscape' => [513, 512, [null, null], [0, 0, 512]],
            'horizontal flip' => [513, 512, [null, IMG_FLIP_HORIZONTAL], [1, 0, 512]],
            'vertical flip' => [512, 513, [null, IMG_FLIP_VERTICAL], [0, 1, 512]],
            'rotated 90' => [513, 512, [90, null], [1, 0, 512]],
            'rotated 180' => [513, 512, [180, null], [1, 0, 512]],
            'rotated 270' => [512, 513, [270, null], [0, 1, 512]],
        ];
    }
}
