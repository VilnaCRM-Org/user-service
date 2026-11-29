<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\InvalidAvatarException;
use App\User\Infrastructure\Adapter\GdAvatarImageNormalizer;
use PHPUnit\Framework\Attributes\DataProvider;

final class GdAvatarImageNormalizerTest extends UnitTestCase
{
    private const FIXTURES = __DIR__ . '/../../../../Fixtures/Avatar/';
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

    #[DataProvider('acceptedFixtures')]
    public function testAcceptedTypesAreReencodedToFixedSizeWebp(string $fixture): void
    {
        $output = $this->normalizer->normalize($this->fixture($fixture));

        $info = getimagesizefromstring($output);
        $this->assertIsArray($info);
        $this->assertSame(IMAGETYPE_WEBP, $info[2]);
        $this->assertSame(GdAvatarImageNormalizer::OUTPUT_SIZE, $info[0]);
        $this->assertSame(GdAvatarImageNormalizer::OUTPUT_SIZE, $info[1]);
    }

    /**
     * @return array<string, array{string}>
     */
    public static function acceptedFixtures(): array
    {
        return [
            'jpeg' => ['photo.jpg'],
            'png' => ['photo.png'],
            'webp' => ['photo.webp'],
        ];
    }

    public function testExifAndGpsMetadataAreStripped(): void
    {
        $source = $this->fixture('photo-with-exif-gps.jpg');
        $this->assertStringContainsString('SENTINEL-EXIF-GPS', $source);

        $output = $this->normalizer->normalize($source);

        $this->assertStringNotContainsString('SENTINEL-EXIF-GPS', $output);
        $this->assertStringNotContainsString('Exif', $output);
        $this->assertStringNotContainsString('GPSLatitude', $output);
    }

    public function testPayloadAppendedToAnImageIsDropped(): void
    {
        $source = $this->fixture('photo.png') . '<?php echo "pwned"; ?>';

        $output = $this->normalizer->normalize($source);

        $this->assertStringNotContainsString('pwned', $output);
    }

    public function testNonImageBytesAreRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('Only JPEG, PNG and WebP images are accepted.');

        $this->normalizer->normalize($this->fixture('not-an-image.txt'));
    }

    public function testBytesThatDoNotMatchTheFileExtensionAreRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);

        $this->normalizer->normalize($this->fixture('fake-image.png'));
    }

    public function testUnacceptedImageTypeIsRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('Only JPEG, PNG and WebP images are accepted.');

        $this->normalizer->normalize($this->fixture('photo.gif'));
    }

    public function testEmptyContentIsRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);

        $this->normalizer->normalize('');
    }

    public function testOversizedFileIsRejectedBeforeDecoding(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('must not be larger than 100 bytes');

        (new GdAvatarImageNormalizer(100, self::MAX_DIMENSION, self::MAX_PIXELS))
            ->normalize($this->fixture('photo.png'));
    }

    public function testFileExactlyAtTheSizeLimitIsAccepted(): void
    {
        $source = $this->fixture('photo.png');

        $output = (new GdAvatarImageNormalizer(
            strlen($source),
            self::MAX_DIMENSION,
            self::MAX_PIXELS
        ))
            ->normalize($source);

        $this->assertNotSame('', $output);
    }

    public function testTooSmallImageIsRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('at least 32x32 pixels');

        $this->normalizer->normalize($this->fixture('too-small.png'));
    }

    public function testImageWiderThanTheDimensionLimitIsRejected(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('must not exceed 200x200 pixels');

        (new GdAvatarImageNormalizer(self::MAX_BYTES, 200, self::MAX_PIXELS))
            ->normalize($this->fixture('photo.webp'));
    }

    public function testImageTallerThanTheDimensionLimitIsRejected(): void
    {
        $tall = $this->png(40, 300);

        $this->expectException(InvalidAvatarException::class);

        (new GdAvatarImageNormalizer(self::MAX_BYTES, 200, self::MAX_PIXELS))->normalize($tall);
    }

    public function testImageExactlyAtTheDimensionLimitIsAccepted(): void
    {
        $output = (new GdAvatarImageNormalizer(self::MAX_BYTES, 256, self::MAX_PIXELS))
            ->normalize($this->fixture('photo.png'));

        $this->assertNotSame('', $output);
    }

    public function testImageExactlyAtTheMinimumDimensionIsAccepted(): void
    {
        $output = $this->normalizer->normalize($this->png(32, 32));

        $this->assertNotSame('', $output);
    }

    public function testTruncatedImageIsRejected(): void
    {
        $truncated = substr($this->fixture('photo.jpg'), 0, 600);

        $this->expectException(InvalidAvatarException::class);

        $this->normalizer->normalize($truncated);
    }

    public function testNonSquareImagesAreCenterCropped(): void
    {
        $wide = imagecreatetruecolor(300, 100);
        imagefill($wide, 0, 0, (int) imagecolorallocate($wide, 255, 0, 0));
        imagefilledrectangle($wide, 100, 0, 199, 99, (int) imagecolorallocate($wide, 0, 0, 255));
        ob_start();
        imagepng($wide);
        $png = (string) ob_get_clean();

        $output = imagecreatefromstring($this->normalizer->normalize($png));
        $this->assertInstanceOf(\GdImage::class, $output);
        $center = imagecolorat($output, 256, 256);
        $corner = imagecolorat($output, 5, 5);

        $this->assertSame([0, 0, 255], $this->rgb($center));
        $this->assertSame([0, 0, 255], $this->rgb($corner));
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

    public function testTheGdWarningHandlerIsRestoredAfterwards(): void
    {
        $before = $this->currentErrorHandler();

        $this->normalizer->normalize($this->fixture('photo.png'));

        $this->assertSame($before, $this->currentErrorHandler());
    }

    public function testTheGdWarningHandlerIsRestoredAfterAFailure(): void
    {
        $before = $this->currentErrorHandler();

        try {
            $this->normalizer->normalize('not an image');
            $this->fail('Expected InvalidAvatarException was not thrown');
        } catch (InvalidAvatarException $exception) {
            $this->assertNotSame('', $exception->getMessage());
        }

        $this->assertSame($before, $this->currentErrorHandler());
    }

    private function currentErrorHandler(): ?callable
    {
        $handler = set_error_handler(static fn (): bool => false);
        restore_error_handler();

        return $handler;
    }

    /**
     * @return array{int, int, int}
     */
    private function rgb(int $color): array
    {
        return [($color >> 16) & 0xFF, ($color >> 8) & 0xFF, $color & 0xFF];
    }

    private function png(int $width, int $height): string
    {
        $image = imagecreatetruecolor($width, $height);
        ob_start();
        imagepng($image);

        return (string) ob_get_clean();
    }

    private function fixture(string $name): string
    {
        return (string) file_get_contents(self::FIXTURES . $name);
    }
}
