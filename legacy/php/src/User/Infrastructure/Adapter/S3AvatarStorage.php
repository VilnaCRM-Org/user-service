<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Exception\AvatarStorageException;
use Aws\Exception\AwsException;
use Aws\Exception\CredentialsException;
use Aws\S3\S3Client;
use InvalidArgumentException;

/**
 * Keeps avatars as objects of an S3 bucket (AWS S3 or any S3-compatible store). Production serves
 * them through a CDN in front of the bucket; this adapter only writes, reads and deletes.
 * Credentials come from the SDK default provider chain (IRSA, pod identity, environment).
 */
final readonly class S3AvatarStorage implements AvatarStorageInterface
{
    private const NOT_FOUND_CODE = 'NoSuchKey';
    private const CACHE_CONTROL = 'public, max-age=86400, immutable';
    private const CONTENT_DISPOSITION = 'inline; filename="avatar.webp"';

    private string $prefix;

    public function __construct(
        private S3Client $client,
        private string $bucket,
        string $prefix = ''
    ) {
        if ($bucket === '') {
            throw new InvalidArgumentException('AVATAR_S3_BUCKET must not be empty.');
        }

        $trimmed = trim($prefix, '/');
        $this->prefix = $trimmed === '' ? '' : $trimmed . '/';
    }

    #[\Override]
    public function put(string $key, string $contents, string $contentType): void
    {
        $objectKey = $this->objectKeyFor($key)
            ?? throw new AvatarStorageException('Invalid avatar key.');

        try {
            $this->client->putObject([
                'Bucket' => $this->bucket,
                'Key' => $objectKey,
                'Body' => $contents,
                'ContentType' => $contentType,
                'CacheControl' => self::CACHE_CONTROL,
                'ContentDisposition' => self::CONTENT_DISPOSITION,
            ]);
        } catch (AwsException | CredentialsException $error) {
            throw new AvatarStorageException('The avatar could not be stored.', previous: $error);
        }
    }

    #[\Override]
    public function get(string $key): ?string
    {
        $objectKey = $this->objectKeyFor($key);
        if ($objectKey === null) {
            return null;
        }

        try {
            $result = $this->client->getObject(['Bucket' => $this->bucket, 'Key' => $objectKey]);
        } catch (AwsException $error) {
            if ($error->getAwsErrorCode() === self::NOT_FOUND_CODE) {
                return null;
            }

            throw new AvatarStorageException('The avatar could not be read.', previous: $error);
        } catch (CredentialsException $error) {
            throw new AvatarStorageException('The avatar could not be read.', previous: $error);
        }

        return (string) $result['Body'];
    }

    #[\Override]
    public function delete(string $key): void
    {
        $objectKey = $this->objectKeyFor($key);
        if ($objectKey === null) {
            return;
        }

        try {
            $this->client->deleteObject(['Bucket' => $this->bucket, 'Key' => $objectKey]);
        } catch (AwsException | CredentialsException $error) {
            throw new AvatarStorageException('The avatar could not be removed.', previous: $error);
        }
    }

    private function objectKeyFor(string $key): ?string
    {
        if (preg_match('/^' . AvatarStorageInterface::KEY_PATTERN . '$/D', $key) !== 1) {
            return null;
        }

        return $this->prefix . $key;
    }
}
