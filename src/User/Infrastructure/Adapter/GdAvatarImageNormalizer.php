<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Domain\Contract\AvatarImageNormalizerInterface;
use App\User\Domain\Exception\InvalidAvatarException;

/**
 * Validates an upload by its bytes (never by file name or client MIME type) and
 * re-encodes it to a fixed-size WebP. Re-encoding drops every metadata block
 * (EXIF/GPS, XMP, ICC, comments) and any payload appended to the original file.
 */
final readonly class GdAvatarImageNormalizer implements AvatarImageNormalizerInterface
{
    public const OUTPUT_SIZE = 512;
    private const MIN_DIMENSION = 32;
    private const QUALITY = 85;
    private const ACCEPTED_TYPES = [IMAGETYPE_JPEG, IMAGETYPE_PNG, IMAGETYPE_WEBP];

    public function __construct(
        private int $maxBytes,
        private int $maxDimension
    ) {
    }

    #[\Override]
    public function normalize(string $contents): string
    {
        if (strlen($contents) > $this->maxBytes) {
            throw new InvalidAvatarException(
                sprintf('The image must not be larger than %d bytes.', $this->maxBytes)
            );
        }

        set_error_handler(static fn (): bool => true);

        try {
            return $this->reencode($contents);
        } finally {
            restore_error_handler();
        }
    }

    private function reencode(string $contents): string
    {
        $this->assertAcceptable($contents);

        $source = imagecreatefromstring($contents);
        if ($source === false) {
            throw new InvalidAvatarException('The image could not be decoded.');
        }

        $output = $this->resizeToSquare($source);

        ob_start();
        imagewebp($output, null, self::QUALITY);

        return (string) ob_get_clean();
    }

    private function assertAcceptable(string $contents): void
    {
        $info = getimagesizefromstring($contents);

        if ($info === false || !in_array($info[2], self::ACCEPTED_TYPES, true)) {
            throw new InvalidAvatarException('Only JPEG, PNG and WebP images are accepted.');
        }

        $this->assertDimensions($info[0], $info[1]);
    }

    private function assertDimensions(int $width, int $height): void
    {
        if ($width < self::MIN_DIMENSION || $height < self::MIN_DIMENSION) {
            throw new InvalidAvatarException(
                sprintf('The image must be at least %1$dx%1$d pixels.', self::MIN_DIMENSION)
            );
        }

        if ($width > $this->maxDimension || $height > $this->maxDimension) {
            throw new InvalidAvatarException(
                sprintf('The image must not exceed %1$dx%1$d pixels.', $this->maxDimension)
            );
        }
    }

    private function resizeToSquare(\GdImage $source): \GdImage
    {
        $width = imagesx($source);
        $height = imagesy($source);
        $side = min($width, $height);

        $target = imagecreatetruecolor(self::OUTPUT_SIZE, self::OUTPUT_SIZE);
        imagealphablending($target, false);
        imagesavealpha($target, true);
        imagefill($target, 0, 0, (int) imagecolorallocatealpha($target, 0, 0, 0, 127));
        imagecopyresampled(
            $target,
            $source,
            0,
            0,
            intdiv($width - $side, 2),
            intdiv($height - $side, 2),
            self::OUTPUT_SIZE,
            self::OUTPUT_SIZE,
            $side,
            $side
        );

        return $target;
    }
}
