<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\AvatarStorageException;
use App\User\Infrastructure\Adapter\LocalFilesystemAvatarStorage;
use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\Filesystem\Exception\IOException;
use Symfony\Component\Filesystem\Filesystem;

final class LocalFilesystemAvatarStorageTest extends UnitTestCase
{
    private const KEY = '0123456789abcdef0123456789abcdef.webp';

    private string $directory;
    private LocalFilesystemAvatarStorage $storage;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->directory = sys_get_temp_dir() . '/avatar-storage-' . bin2hex(random_bytes(6));
        $this->storage = new LocalFilesystemAvatarStorage($this->directory . '/', new Filesystem());
    }

    #[\Override]
    protected function tearDown(): void
    {
        (new Filesystem())->remove($this->directory);
        parent::tearDown();
    }

    public function testPutCreatesTheDirectoryAndStoresTheBytes(): void
    {
        $this->storage->put(self::KEY, 'bytes', 'image/webp');

        $this->assertSame('bytes', file_get_contents($this->directory . '/' . self::KEY));
        $this->assertSame('bytes', $this->storage->get(self::KEY));
    }

    public function testGetReturnsNullForAnUnknownKey(): void
    {
        $this->assertNull($this->storage->get(self::KEY));
    }

    public function testDeleteRemovesTheObjectAndIsIdempotent(): void
    {
        $this->storage->put(self::KEY, 'bytes', 'image/webp');

        $this->storage->delete(self::KEY);
        $this->storage->delete(self::KEY);

        $this->assertNull($this->storage->get(self::KEY));
    }

    #[DataProvider('unsafeKeys')]
    public function testUnsafeKeysAreNeverResolvedToAPath(string $key): void
    {
        $this->assertNull($this->storage->get($key));
        $this->storage->delete($key);

        $this->expectException(AvatarStorageException::class);
        $this->storage->put($key, 'bytes', 'image/webp');
    }

    /**
     * @return array<string, array{string}>
     */
    public static function unsafeKeys(): array
    {
        return [
            'traversal' => ['../../etc/passwd'],
            'traversal with valid tail' => ['../0123456789abcdef0123456789abcdef.webp'],
            'sub directory' => ['a/0123456789abcdef0123456789abcdef.webp'],
            'wrong extension' => ['0123456789abcdef0123456789abcdef.php'],
            'upper case' => ['0123456789ABCDEF0123456789ABCDEF.webp'],
            'too short' => ['abc.webp'],
            'trailing newline' => ["0123456789abcdef0123456789abcdef.webp\n"],
            'empty' => [''],
        ];
    }

    public function testPutWrapsFilesystemFailures(): void
    {
        $filesystem = $this->createMock(Filesystem::class);
        $cause = new IOException('disk full');
        $filesystem->method('dumpFile')->willThrowException($cause);

        try {
            (new LocalFilesystemAvatarStorage($this->directory, $filesystem))
                ->put(self::KEY, 'bytes', 'image/webp');
            $this->fail('Expected AvatarStorageException.');
        } catch (AvatarStorageException $error) {
            $this->assertStringContainsString('could not be stored', $error->getMessage());
            $this->assertSame($cause, $error->getPrevious());
        }
    }

    public function testDeleteWrapsFilesystemFailures(): void
    {
        $filesystem = $this->createMock(Filesystem::class);
        $cause = new IOException('read only');
        $filesystem->method('remove')->willThrowException($cause);

        try {
            (new LocalFilesystemAvatarStorage($this->directory, $filesystem))->delete(self::KEY);
            $this->fail('Expected AvatarStorageException.');
        } catch (AvatarStorageException $error) {
            $this->assertStringContainsString('could not be removed', $error->getMessage());
            $this->assertSame($cause, $error->getPrevious());
        }
    }

    public function testGetReturnsNullWhenTheKeyIsADirectory(): void
    {
        mkdir($this->directory . '/' . self::KEY, 0777, true);

        $this->assertNull($this->storage->get(self::KEY));
    }

    public function testPutAndDeleteResolveThePathWithoutADoubleSlash(): void
    {
        $filesystem = $this->createMock(Filesystem::class);
        $expected = $this->directory . '/' . self::KEY;
        $filesystem->expects($this->once())->method('dumpFile')
            ->with($this->identicalTo($expected), 'bytes');
        $filesystem->expects($this->once())->method('remove')
            ->with($this->identicalTo($expected));

        $storage = new LocalFilesystemAvatarStorage($this->directory . '/', $filesystem);
        $storage->put(self::KEY, 'bytes', 'image/webp');
        $storage->delete(self::KEY);
    }
}
