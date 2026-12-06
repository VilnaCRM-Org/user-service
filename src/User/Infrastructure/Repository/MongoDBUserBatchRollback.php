<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Repository;

use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\User;

use function array_diff;
use function array_map;
use function array_values;

use Doctrine\ODM\MongoDB\DocumentManager;
use Psr\Log\LoggerInterface;
use Throwable;

/**
 * Undoes a failed user batch by a compensating delete, because a standalone
 * MongoDB server has no transactions. Users that existed before the batch are kept.
 */
final readonly class MongoDBUserBatchRollback
{
    public function __construct(
        private DocumentManager $documentManager,
        private LoggerInterface $logger
    ) {
    }

    /**
     * @return list<string>
     */
    public function existingIds(UserCollection $users): array
    {
        $collection = $this->documentManager->getDocumentCollection(User::class);
        $existing = $collection->distinct('_id', ['_id' => ['$in' => $this->ids($users)]]);

        return array_values(array_map(strval(...), $existing));
    }

    /**
     * @param list<string> $existingIds
     */
    public function undo(
        UserCollection $attemptedUsers,
        array $existingIds,
        Throwable $original
    ): void {
        $idsToDelete = array_values(array_diff($this->ids($attemptedUsers), $existingIds));
        $collection = $this->documentManager->getDocumentCollection(User::class);

        try {
            $collection->deleteMany(['_id' => ['$in' => $idsToDelete]]);
        } catch (Throwable $rollbackError) {
            $this->logger->error('Failed to roll back a failed user batch', [
                'error' => $rollbackError->getMessage(),
                'exception_class' => $rollbackError::class,
                'original_exception_class' => $original::class,
            ]);
        }
    }

    /**
     * @return list<string>
     */
    private function ids(UserCollection $users): array
    {
        return array_map(
            static fn (User $user): string => $user->getId(),
            $users->users
        );
    }
}
