<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\AvatarStorageException;
use App\User\Infrastructure\Adapter\S3AvatarStorage;
use Aws\CommandInterface;
use Aws\Credentials\Credentials;
use Aws\Exception\CredentialsException;
use Aws\MockHandler;
use Aws\Result;
use Aws\S3\Exception\S3Exception;
use Aws\S3\S3Client;
use GuzzleHttp\Psr7\Utils;
use PHPUnit\Framework\Attributes\DataProvider;
use Psr\Http\Message\RequestInterface;

final class S3AvatarStorageTest extends UnitTestCase
{
    private const KEY = '0123456789abcdef0123456789abcdef.webp';

    private MockHandler $handler;

    /** @var array<int, CommandInterface> */
    private array $commands = [];

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->handler = new MockHandler();
        $this->commands = [];
    }

    public function testPutWritesTheObjectWithContentTypeAndCacheControl(): void
    {
        $this->handler->append(new Result([]));

        $this->storage('')->put(self::KEY, 'bytes', 'image/webp');

        $command = $this->commands[0];
        $this->assertSame('PutObject', $command->getName());
        $this->assertSame('avatars-bucket', $command['Bucket']);
        $this->assertSame(self::KEY, $command['Key']);
        $this->assertSame('bytes', $command['Body']);
        $this->assertSame('image/webp', $command['ContentType']);
        $this->assertSame('public, max-age=86400, immutable', $command['CacheControl']);
        $this->assertSame('inline; filename="avatar.webp"', $command['ContentDisposition']);
    }

    public function testPrefixIsNormalizedAndPrependedToTheObjectKey(): void
    {
        $this->handler->append(new Result([]), new Result([]));

        $this->storage('/avatars//')->put(self::KEY, 'b', 'image/webp');
        $this->storage('avatars')->delete(self::KEY);

        $this->assertSame('avatars/' . self::KEY, $this->commands[0]['Key']);
        $this->assertSame('avatars/' . self::KEY, $this->commands[1]['Key']);
    }

    public function testPutRejectsAnInvalidKeyWithoutCallingS3(): void
    {
        $this->expectException(AvatarStorageException::class);

        try {
            $this->storage('')->put('../evil', 'b', 'image/webp');
        } finally {
            $this->assertSame([], $this->commands);
        }
    }

    public function testPutMapsSdkErrors(): void
    {
        $cause = $this->s3Error('PutObject', 'AccessDenied');
        $this->handler->append($cause);

        $error = $this->catchStorageError(
            fn () => $this->storage('')->put(self::KEY, 'b', 'image/webp')
        );

        $this->assertSame('The avatar could not be stored.', $error->getMessage());
        $this->assertSame($cause, $error->getPrevious());
    }

    public function testPutMapsCredentialErrors(): void
    {
        $cause = new CredentialsException('no credentials');
        $this->handler->append($cause);

        $error = $this->catchStorageError(
            fn () => $this->storage('')->put(self::KEY, 'b', 'image/webp')
        );

        $this->assertSame($cause, $error->getPrevious());
    }

    public function testGetReturnsTheBody(): void
    {
        $this->handler->append(new Result(['Body' => Utils::streamFor('image-bytes')]));

        $this->assertSame('image-bytes', $this->storage('p')->get(self::KEY));
        $this->assertSame('GetObject', $this->commands[0]->getName());
        $this->assertSame('p/' . self::KEY, $this->commands[0]['Key']);
        $this->assertSame('avatars-bucket', $this->commands[0]['Bucket']);
    }

    public function testGetReturnsNullForAMissingObject(): void
    {
        $this->handler->append($this->s3Error('GetObject', 'NoSuchKey'));

        $this->assertNull($this->storage('')->get(self::KEY));
    }

    public function testGetReturnsNullForAnInvalidKeyWithoutCallingS3(): void
    {
        $this->assertNull($this->storage('')->get('nope'));
        $this->assertSame([], $this->commands);
    }

    public function testGetMapsOtherSdkErrors(): void
    {
        $cause = $this->s3Error('GetObject', 'InternalError');
        $this->handler->append($cause);

        $error = $this->catchStorageError(fn () => $this->storage('')->get(self::KEY));

        $this->assertSame('The avatar could not be read.', $error->getMessage());
        $this->assertSame($cause, $error->getPrevious());
    }

    public function testGetMapsCredentialErrors(): void
    {
        $cause = new CredentialsException('no credentials');
        $this->handler->append($cause);

        $error = $this->catchStorageError(fn () => $this->storage('')->get(self::KEY));

        $this->assertSame($cause, $error->getPrevious());
    }

    public function testDeleteRemovesTheObject(): void
    {
        $this->handler->append(new Result([]));

        $this->storage('')->delete(self::KEY);

        $this->assertSame('DeleteObject', $this->commands[0]->getName());
        $this->assertSame(self::KEY, $this->commands[0]['Key']);
        $this->assertSame('avatars-bucket', $this->commands[0]['Bucket']);
    }

    public function testDeletingAMissingObjectIsNotAnError(): void
    {
        $this->handler->append(new Result(['DeleteMarker' => false]));

        $this->storage('')->delete(self::KEY);

        $this->assertCount(1, $this->commands);
    }

    public function testDeleteIgnoresAnInvalidKeyWithoutCallingS3(): void
    {
        $this->storage('')->delete('nope');

        $this->assertSame([], $this->commands);
    }

    public function testDeleteMapsSdkErrors(): void
    {
        $cause = $this->s3Error('DeleteObject', 'AccessDenied');
        $this->handler->append($cause);

        $error = $this->catchStorageError(fn () => $this->storage('')->delete(self::KEY));

        $this->assertSame('The avatar could not be removed.', $error->getMessage());
        $this->assertSame($cause, $error->getPrevious());
    }

    public function testDeleteMapsCredentialErrors(): void
    {
        $cause = new CredentialsException('no credentials');
        $this->handler->append($cause);

        $error = $this->catchStorageError(fn () => $this->storage('')->delete(self::KEY));

        $this->assertSame($cause, $error->getPrevious());
    }

    public function testEmptyBucketIsRejected(): void
    {
        $this->expectException(\InvalidArgumentException::class);
        $this->expectExceptionMessage('AVATAR_S3_BUCKET must not be empty.');

        new S3AvatarStorage($this->client(), '');
    }

    /**
     * @return array<string, array{string}>
     */
    public static function invalidKeyProvider(): array
    {
        return [
            'leading character' => ['a' . self::KEY],
            'trailing path' => [self::KEY . '/x'],
            'trailing newline' => [self::KEY . "\n"],
        ];
    }

    #[DataProvider('invalidKeyProvider')]
    public function testInvalidKeysNeverReachS3(string $key): void
    {
        $storage = $this->storage('');

        $this->assertNull($storage->get($key));
        $storage->delete($key);
        $error = $this->catchStorageError(
            static fn () => $storage->put($key, 'b', 'image/webp')
        );

        $this->assertSame('Invalid avatar key.', $error->getMessage());
        $this->assertSame([], $this->commands);
    }

    private function catchStorageError(callable $action): AvatarStorageException
    {
        try {
            $action();
        } catch (AvatarStorageException $error) {
            return $error;
        }

        $this->fail('Expected AvatarStorageException.');
    }

    private function client(): S3Client
    {
        return new S3Client([
            'version' => 'latest',
            'region' => 'eu-central-1',
            'credentials' => new Credentials('key', 'secret'),
            'handler' => $this->handler,
        ]);
    }

    private function storage(string $prefix): S3AvatarStorage
    {
        $client = $this->client();
        $client->getHandlerList()->appendInit(
            function (callable $next): callable {
                return function (
                    CommandInterface $command,
                    ?RequestInterface $request = null
                ) use ($next) {
                    $this->commands[] = $command;

                    return $next($command, $request);
                };
            },
            'record'
        );

        return new S3AvatarStorage($client, 'avatars-bucket', $prefix);
    }

    private function s3Error(string $operation, string $code): S3Exception
    {
        return new S3Exception(
            $code,
            new \Aws\Command($operation),
            ['code' => $code]
        );
    }
}
