<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Exception\AvatarStorageException;
use Psr\Log\LoggerInterface;

/**
 * Clean-up (replace, remove, user deletion) happens after the database change was
 * committed, so a storage failure must not fail the request. The orphan is logged.
 */
final readonly class FailSafeAvatarStorage implements AvatarStorageInterface
{
    public function __construct(
        private AvatarStorageInterface $inner,
        private LoggerInterface $logger
    ) {
    }

    #[\Override]
    public function put(string $key, string $contents, string $contentType): void
    {
        $this->inner->put($key, $contents, $contentType);
    }

    #[\Override]
    public function get(string $key): ?string
    {
        return $this->inner->get($key);
    }

    #[\Override]
    public function delete(string $key): void
    {
        try {
            $this->inner->delete($key);
        } catch (AvatarStorageException $error) {
            $this->logger->warning('Orphaned avatar object could not be deleted', [
                'operation' => 'avatar.cleanup',
                'avatar_key' => $key,
                'error' => $error->getMessage(),
            ]);
        }
    }
}
