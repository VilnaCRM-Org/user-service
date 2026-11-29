<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Domain\Contract\AvatarImageNormalizerInterface;
use App\User\Domain\Exception\AvatarStorageException;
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
    /**
     * Rotation is by multiples of 90 degrees only, so no area is left uncovered and the
     * background colour of the rotation is irrelevant.
     */
    private const ROTATION_BACKGROUND = 0;
    private const UPRIGHT = [null, null];
    /**
     * EXIF orientation => [counter-clockwise rotation in degrees or null, flip mode or null].
     * Orientation 1 (and anything unknown) needs no transformation.
     */
    private const ORIENTATIONS = [
        2 => [null, IMG_FLIP_HORIZONTAL],
        3 => [180, null],
        4 => [null, IMG_FLIP_VERTICAL],
        5 => [90, IMG_FLIP_VERTICAL],
        6 => [270, null],
        7 => [270, IMG_FLIP_VERTICAL],
        8 => [90, null],
    ];

    public function __construct(
        private int $maxBytes,
        private int $maxDimension,
        private int $maxPixels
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

        $output = $this->resizeToSquare($this->orient($source, $contents));

        ob_start();
        $written = imagewebp($output, null, self::QUALITY);

        return $this->assertEncoded($written, ob_get_clean());
    }

    private function assertEncoded(bool $written, string|false $output): string
    {
        if (!$written || $output === false || $output === '') {
            throw new AvatarStorageException('The image could not be encoded.');
        }

        return $output;
    }

    /**
     * Phone cameras store the pixels unrotated and record the rotation in the EXIF
     * Orientation tag; re-encoding drops the tag, so the rotation is applied first.
     */
    private function orient(\GdImage $image, string $contents): \GdImage
    {
        [$angle, $flip] = $this->readTransform($contents);

        if ($angle !== null) {
            $rotated = imagerotate($image, $angle, self::ROTATION_BACKGROUND);
            $image = $rotated instanceof \GdImage ? $rotated : $image;
        }

        if ($flip !== null) {
            imageflip($image, $flip);
        }

        return $image;
    }

    /**
     * @return array{int|null, int|null}
     */
    private function readTransform(string $contents): array
    {
        $orientation = $this->readOrientation($contents);

        return $orientation === null
            ? self::UPRIGHT
            : (self::ORIENTATIONS[$orientation] ?? self::UPRIGHT);
    }

    private function readOrientation(string $contents): ?int
    {
        $stream = fopen('php://memory', 'r+b');
        if ($stream === false) {
            return null;
        }

        fwrite($stream, $contents);
        $exif = exif_read_data($stream, 'IFD0');
        fclose($stream);

        $orientation = is_array($exif) ? ($exif['Orientation'] ?? null) : null;

        return is_int($orientation) ? $orientation : null;
    }

    private function assertAcceptable(string $contents): void
    {
        $info = getimagesizefromstring($contents);

        if ($info === false || !in_array($info[2], self::ACCEPTED_TYPES, true)) {
            throw new InvalidAvatarException('Only JPEG, PNG and WebP images are accepted.');
        }

        $this->assertDimensions($info[0], $info[1]);
        $this->assertPixelBudget($info[0], $info[1]);
    }

    private function assertPixelBudget(int $width, int $height): void
    {
        if ($width * $height > $this->maxPixels) {
            throw new InvalidAvatarException(
                sprintf('The image must not exceed %d pixels in total.', $this->maxPixels)
            );
        }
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
