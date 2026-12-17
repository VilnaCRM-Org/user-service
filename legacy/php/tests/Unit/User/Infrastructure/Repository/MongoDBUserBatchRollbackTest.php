<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Repository;

use App\Tests\Shared\User\Factory\TestUserFactory;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\User;
use App\User\Infrastructure\Repository\MongoDBUserBatchRollback;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\Collection;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;
use RuntimeException;

final class MongoDBUserBatchRollbackTest extends UnitTestCase
{
    private Collection&MockObject $collection;
    private LoggerInterface&MockObject $logger;
    private MongoDBUserBatchRollback $rollback;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->collection = $this->createMock(Collection::class);
        $this->logger = $this->createMock(LoggerInterface::class);
        $documentManager = $this->createMock(DocumentManager::class);
        $documentManager->method('getDocumentCollection')
            ->with(User::class)
            ->willReturn($this->collection);
        $this->rollback = new MongoDBUserBatchRollback($documentManager, $this->logger);
    }

    public function testExistingIdsReturnsTheIdsThatAreAlreadyStored(): void
    {
        $users = $this->users(2);
        $stored = $users->users[1]->getId();
        $this->collection->expects($this->once())
            ->method('distinct')
            ->with('_id', ['_id' => ['$in' => $this->ids($users)]])
            ->willReturn([$stored]);

        self::assertSame([$stored], $this->rollback->existingIds($users));
    }

    public function testUndoDeletesTheAttemptedUsersExceptTheExistingOnes(): void
    {
        $users = $this->users(3);
        $existing = [$users->users[0]->getId()];
        $this->collection->expects($this->once())
            ->method('deleteMany')
            ->with(['_id' => ['$in' => [$users->users[1]->getId(), $users->users[2]->getId()]]]);

        $this->rollback->undo($users, $existing, new RuntimeException('original'));
    }

    public function testUndoLogsAFailedDeleteWithTheOriginalErrorClass(): void
    {
        $this->collection->method('deleteMany')
            ->willThrowException(new RuntimeException('mongo is down'));
        $this->logger->expects($this->once())->method('error')->with(
            'Failed to roll back a failed user batch',
            [
                'error' => 'mongo is down',
                'exception_class' => RuntimeException::class,
                'original_exception_class' => \LogicException::class,
            ]
        );

        $this->rollback->undo($this->users(1), [], new \LogicException('original'));
    }

    private function users(int $count): UserCollection
    {
        return (new TestUserFactory($this->faker))->users($count);
    }

    /**
     * @return list<string>
     */
    private function ids(UserCollection $users): array
    {
        return array_map(static fn (User $user): string => $user->getId(), $users->users);
    }
}
