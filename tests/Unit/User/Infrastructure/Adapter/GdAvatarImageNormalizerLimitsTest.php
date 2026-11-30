<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\InvalidAvatarException;
use App\User\Infrastructure\Adapter\GdAvatarImageNormalizer;

final class GdAvatarImageNormalizerLimitsTest extends UnitTestCase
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

    public function testNarrowImageBelowMinimumHeightIsRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);

        $this->normalizer->normalize($this->png(100, 31));
    }

    public function testNarrowImageBelowMinimumWidthIsRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);

        $this->normalizer->normalize($this->png(31, 100));
    }

    public function testImageAboveThePixelBudgetIsRejectedBeforeDecoding(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('must not exceed 1599 pixels in total');

        (new GdAvatarImageNormalizer(self::MAX_BYTES, self::MAX_DIMENSION, 1599))
            ->normalize($this->png(40, 40));
    }

    public function testImageExactlyAtThePixelBudgetIsAccepted(): void
    {
        $output = (new GdAvatarImageNormalizer(self::MAX_BYTES, self::MAX_DIMENSION, 1600))
            ->normalize($this->png(40, 40));

        $this->assertNotSame('', $output);
    }

    public function testThePixelBudgetUsesWidthTimesHeightOfWideImages(): void
    {
        $this->assertBudget(100, 40, 4000, true);
        $this->assertBudget(100, 40, 3999, false);
    }

    public function testThePixelBudgetUsesWidthTimesHeightOfTallImages(): void
    {
        $this->assertBudget(40, 100, 4000, true);
        $this->assertBudget(40, 100, 3999, false);
    }

    private function assertBudget(int $width, int $height, int $budget, bool $accepted): void
    {
        $normalizer = new GdAvatarImageNormalizer(self::MAX_BYTES, self::MAX_DIMENSION, $budget);
        $png = $this->png($width, $height);

        if (!$accepted) {
            $this->expectException(InvalidAvatarException::class);
        }

        $this->assertNotSame('', $normalizer->normalize($png));
    }

    private function png(int $width, int $height): string
    {
        $image = imagecreatetruecolor($width, $height);
        ob_start();
        imagepng($image);

        return (string) ob_get_clean();
    }
}
