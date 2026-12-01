<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Repository\MongoDBSocialIdentityRepository;
use DateTimeImmutable;
use RuntimeException;

final class MongoDBSocialIdentityRepositoryLinkingTest extends
    MongoDBSocialIdentityRepositoryTestCase
{
    public function testSaveMapsADuplicateProviderAccountToAnAlreadyLinkedRefusal(): void
    {
        $identity = $this->createIdentity();
        $this->documentManager->method('flush')->willThrowException(new RuntimeException(
            'E11000 duplicate key, index: provider_1_provider_id_1 dup key'
        ));
        $this->documentManager->expects($this->once())->method('detach')->with($identity);

        $this->expectException(ProviderAccountAlreadyLinkedException::class);

        $this->createRepository()->save($identity);
    }

    public function testSaveMapsADuplicateUserProviderPairToAnAlreadyLinkedRefusal(): void
    {
        $this->documentManager->method('flush')->willThrowException(new RuntimeException(
            'E11000 duplicate key, index: user_id_1_provider_1 dup key'
        ));

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->createRepository()->save($this->createIdentity());
    }

    public function testSaveRethrowsADuplicateKeyOfAnUnknownIndex(): void
    {
        $this->documentManager->method('flush')->willThrowException(
            new RuntimeException('E11000 duplicate key, index: _id_ dup key', 11000)
        );

        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage('_id_');

        $this->createRepository()->save($this->createIdentity());
    }

    public function testSaveRethrowsOtherFailuresAfterDetaching(): void
    {
        $identity = $this->createIdentity();
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('connection lost'));
        $this->documentManager->expects($this->once())->method('detach')->with($identity);

        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage('connection lost');

        $this->createRepository()->save($identity);
    }

    public function testFindByUserIdReturnsOldestFirstAsList(): void
    {
        $userId = $this->faker->uuid();
        $first = $this->createIdentity();
        $second = $this->createIdentity();
        $repository = $this->getMockBuilder(MongoDBSocialIdentityRepository::class)
            ->setConstructorArgs([$this->documentManager, $this->registry])
            ->onlyMethods(['findBy'])
            ->getMock();
        $repository->expects($this->once())
            ->method('findBy')
            ->with(['userId' => $userId], ['createdAt' => 'asc'])
            ->willReturn([3 => $first, 7 => $second]);

        $this->assertSame([$first, $second], $repository->findByUserId($userId));
    }

    public function testRemoveAndRecordUnlinkWritesBothInOneFlushRecordFirst(): void
    {
        $identity = $this->createIdentity();
        $record = $this->createRecord();
        $calls = [];
        $this->recordCalls($calls);

        $this->createRepository()->removeAndRecordUnlink($identity, $record);

        $this->assertSame(
            [['persist', $record], ['remove', $identity], ['flush', null]],
            $calls
        );
    }

    public function testRemoveAndRecordUnlinkDetachesAndReportsAConcurrentUnlink(): void
    {
        $identity = $this->createIdentity();
        $record = $this->createRecord();
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('E11000 duplicate key'));
        $detached = [];
        $this->documentManager->expects($this->exactly(2))
            ->method('detach')
            ->willReturnCallback(static function (object $d) use (&$detached): void {
                $detached[] = $d;
            });

        try {
            $this->createRepository()->removeAndRecordUnlink($identity, $record);
            $this->fail('A concurrent unlink must be reported.');
        } catch (SocialIdentityNotFoundException) {
            $this->assertSame([$identity, $record], $detached);
        }
    }

    public function testRemoveAndRecordUnlinkRethrowsOtherFailures(): void
    {
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('connection lost'));

        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage('connection lost');

        $this->createRepository()
            ->removeAndRecordUnlink($this->createIdentity(), $this->createRecord());
    }

    public function testRestoreAndForgetUnlinkWritesBothInOneFlush(): void
    {
        $identity = $this->createIdentity();
        $record = $this->createRecord();
        $calls = [];
        $this->recordCalls($calls);

        $this->createRepository()->restoreAndForgetUnlink($identity, $record);

        $this->assertSame(
            [['persist', $identity], ['remove', $record], ['flush', null]],
            $calls
        );
    }

    public function testRestoreAndForgetUnlinkMapsADuplicateToAnAlreadyLinkedRefusal(): void
    {
        $identity = $this->createIdentity();
        $record = $this->createRecord();
        $this->documentManager->method('flush')->willThrowException(new RuntimeException(
            'E11000 duplicate key, index: provider_1_provider_id_1 dup key'
        ));
        $this->documentManager->expects($this->exactly(2))->method('detach');

        $this->expectException(ProviderAccountAlreadyLinkedException::class);

        $this->createRepository()->restoreAndForgetUnlink($identity, $record);
    }

    #[\Override]
    protected function documentClass(): string
    {
        return SocialIdentity::class;
    }

    #[\Override]
    protected function createEntity(): object
    {
        return $this->createIdentity();
    }

    #[\Override]
    protected function deleteWithRepository(object $entity): void
    {
        assert($entity instanceof SocialIdentity);
        $this->createRepository()->delete($entity);
    }

    private function createRepository(): MongoDBSocialIdentityRepository
    {
        return new MongoDBSocialIdentityRepository($this->documentManager, $this->registry);
    }

    /**
     * @param list<array{0: string, 1: object|null}> $calls
     */
    private function recordCalls(array &$calls): void
    {
        foreach (['persist', 'remove'] as $method) {
            $this->documentManager->method($method)->willReturnCallback(
                static function (object $d) use (&$calls, $method): void {
                    $calls[] = [$method, $d];
                }
            );
        }
        $this->documentManager->method('flush')->willReturnCallback(
            static function () use (&$calls): void {
                $calls[] = ['flush', null];
            }
        );
    }

    private function createRecord(): UnlinkedSocialIdentity
    {
        return new UnlinkedSocialIdentity(
            $this->faker->uuid(),
            new OAuthProvider('github'),
            $this->faker->numerify('######'),
            $this->faker->uuid(),
            new DateTimeImmutable(),
        );
    }

    private function createIdentity(): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            new OAuthProvider('github'),
            $this->faker->numerify('######'),
            $this->faker->uuid(),
            new DateTimeImmutable(),
        );
    }
}
