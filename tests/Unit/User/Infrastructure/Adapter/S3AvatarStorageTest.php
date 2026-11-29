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
        $this->assertSame('public, max-age=86400', $command['CacheControl']);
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
        $this->handler->append($this->s3Error('PutObject', 'AccessDenied'));

        $this->expectException(AvatarStorageException::class);
        $this->expectExceptionMessage('The avatar could not be stored.');

        $this->storage('')->put(self::KEY, 'b', 'image/webp');
    }

    public function testPutMapsCredentialErrors(): void
    {
        $this->handler->append(new CredentialsException('no credentials'));

        $this->expectException(AvatarStorageException::class);

        $this->storage('')->put(self::KEY, 'b', 'image/webp');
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
        $this->handler->append($this->s3Error('GetObject', 'InternalError'));

        $this->expectException(AvatarStorageException::class);
        $this->expectExceptionMessage('The avatar could not be read.');

        $this->storage('')->get(self::KEY);
    }

    public function testGetMapsCredentialErrors(): void
    {
        $this->handler->append(new CredentialsException('no credentials'));

        $this->expectException(AvatarStorageException::class);

        $this->storage('')->get(self::KEY);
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
        $this->handler->append($this->s3Error('DeleteObject', 'AccessDenied'));

        $this->expectException(AvatarStorageException::class);
        $this->expectExceptionMessage('The avatar could not be removed.');

        $this->storage('')->delete(self::KEY);
    }

    public function testDeleteMapsCredentialErrors(): void
    {
        $this->handler->append(new CredentialsException('no credentials'));

        $this->expectException(AvatarStorageException::class);

        $this->storage('')->delete(self::KEY);
    }

    private function storage(string $prefix): S3AvatarStorage
    {
        $client = new S3Client([
            'version' => 'latest',
            'region' => 'eu-central-1',
            'credentials' => new Credentials('key', 'secret'),
            'handler' => $this->handler,
        ]);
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
