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

        $transform = $this->readTransform($contents);
        $output = $this->orient($this->decodeToSquare($contents, $transform), $transform);

        ob_start();
        $written = imagewebp($output, null, self::QUALITY);

        return $this->assertEncoded($written, ob_get_clean());
    }

    /**
     * The decoded bitmap (up to 4 bytes per pixel) is the largest allocation of a request, so it
     * is cropped and shrunk to the output size before anything else touches it. It goes out of
     * scope, and is freed, as soon as this method returns.
     *
     * @param array{int|null, int|null} $transform
     */
    private function decodeToSquare(string $contents, array $transform): \GdImage
    {
        $source = imagecreatefromstring($contents);
        if ($source === false) {
            throw new InvalidAvatarException('The image could not be decoded.');
        }

        return $this->resizeToSquare($source, $transform);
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
     * Orientation tag; re-encoding drops the tag, so the rotation is applied to the
     * (already small) square first.
     *
     * @param array{int|null, int|null} $transform
     */
    private function orient(\GdImage $image, array $transform): \GdImage
    {
        [$angle, $flip] = $transform;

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

    /**
     * @param array{int|null, int|null} $transform
     */
    private function resizeToSquare(\GdImage $source, array $transform): \GdImage
    {
        [$x, $y, $side] = $this->squareInSource(imagesx($source), imagesy($source), $transform);

        $target = imagecreatetruecolor(self::OUTPUT_SIZE, self::OUTPUT_SIZE);
        imagealphablending($target, false);
        imagesavealpha($target, true);
        imagecopyresampled(
            $target,
            $source,
            0,
            0,
            $x,
            $y,
            self::OUTPUT_SIZE,
            self::OUTPUT_SIZE,
            $side,
            $side
        );

        return $target;
    }

    /**
     * The centered square of the image as it will look once upright, expressed in the
     * coordinates of the stored (not yet rotated) pixels.
     *
     * @param array{int|null, int|null} $transform
     *
     * @return array{int, int, int}
     */
    private function squareInSource(int $width, int $height, array $transform): array
    {
        [$angle, $flip] = $transform;
        $side = min($width, $height);
        $swapped = $angle === 90 || $angle === 270;
        [$uprightWidth, $uprightHeight] = $swapped ? [$height, $width] : [$width, $height];
        $x = intdiv($uprightWidth - $side, 2);
        $y = intdiv($uprightHeight - $side, 2);
        $x = $flip === IMG_FLIP_HORIZONTAL ? $uprightWidth - $side - $x : $x;
        $y = $flip === IMG_FLIP_VERTICAL ? $uprightHeight - $side - $y : $y;

        return $this->unrotate([$x, $y, $side], $width, $height, $angle);
    }

    /**
     * @param array{int, int, int} $square
     *
     * @return array{int, int, int}
     */
    private function unrotate(array $square, int $width, int $height, ?int $angle): array
    {
        [$x, $y, $side] = $square;

        return match ($angle) {
            90 => [$width - $y - $side, $x, $side],
            180 => [$width - $x - $side, $height - $y - $side, $side],
            270 => [$y, $height - $x - $side, $side],
            default => $square,
        };
    }
}
