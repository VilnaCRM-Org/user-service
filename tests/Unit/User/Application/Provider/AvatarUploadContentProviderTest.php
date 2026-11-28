<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Provider;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Provider\AvatarUploadContentProvider;
use App\User\Domain\Exception\InvalidAvatarException;
use Symfony\Component\HttpFoundation\File\UploadedFile;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\RequestStack;

final class AvatarUploadContentProviderTest extends UnitTestCase
{
    /** @var list<string> */
    private array $tempFiles = [];

    #[\Override]
    protected function tearDown(): void
    {
        foreach ($this->tempFiles as $file) {
            if (is_file($file)) {
                unlink($file);
            }
        }
        parent::tearDown();
    }

    public function testReturnsTheBytesOfTheAvatarPart(): void
    {
        $provider = $this->providerWith($this->upload('abc'), 10);

        $this->assertSame('abc', $provider->getContent());
    }

    public function testReadsAtMostOneByteMoreThanTheLimit(): void
    {
        $provider = $this->providerWith($this->upload('0123456789'), 4);

        $this->assertSame('01234', $provider->getContent());
    }

    public function testFailsWithoutARequest(): void
    {
        $provider = new AvatarUploadContentProvider(new RequestStack(), 10);

        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('named "avatar"');

        $provider->getContent();
    }

    public function testFailsWhenThePartIsMissing(): void
    {
        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('named "avatar"');

        $this->providerWith(null, 10)->getContent();
    }

    public function testFailsWhenThePartIsAnotherFieldName(): void
    {
        $request = new Request([], [], [], [], ['photo' => $this->upload('abc')]);
        $stack = new RequestStack();
        $stack->push($request);

        $this->expectException(InvalidAvatarException::class);

        (new AvatarUploadContentProvider($stack, 10))->getContent();
    }

    public function testFailsWhenTheUploadErrored(): void
    {
        $path = $this->tempFile('abc');
        $file = new UploadedFile($path, 'a.png', 'image/png', UPLOAD_ERR_INI_SIZE, true);

        $this->expectException(InvalidAvatarException::class);
        $this->expectExceptionMessage('could not be uploaded');

        $this->providerWith($file, 10)->getContent();
    }

    public function testAnUnreadableFileYieldsEmptyContent(): void
    {
        $path = $this->tempFile('abc');
        $file = new UploadedFile($path, 'a.png', 'image/png', UPLOAD_ERR_OK, true);
        unlink($path);
        $provider = $this->providerWith($file, 10);

        set_error_handler(static fn (): bool => true);
        try {
            $this->assertSame('', $provider->getContent());
        } finally {
            restore_error_handler();
        }
    }

    private function providerWith(?UploadedFile $file, int $maxBytes): AvatarUploadContentProvider
    {
        $request = new Request(
            [],
            [],
            [],
            [],
            $file === null ? [] : [AvatarUploadContentProvider::FIELD_NAME => $file]
        );
        $stack = new RequestStack();
        $stack->push($request);

        return new AvatarUploadContentProvider($stack, $maxBytes);
    }

    private function upload(string $contents): UploadedFile
    {
        $path = $this->tempFile($contents);

        return new UploadedFile($path, 'a.png', 'image/png', UPLOAD_ERR_OK, true);
    }

    private function tempFile(string $contents): string
    {
        $path = (string) tempnam(sys_get_temp_dir(), 'avatar-test-');
        file_put_contents($path, $contents);
        $this->tempFiles[] = $path;

        return $path;
    }
}
