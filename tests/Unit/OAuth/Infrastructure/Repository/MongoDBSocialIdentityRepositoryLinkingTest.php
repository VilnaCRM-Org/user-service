<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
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

    public function testSaveMapsTheMongoDuplicateKeyCode(): void
    {
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('write failed', 11000));

        $this->expectException(ProviderAlreadyLinkedException::class);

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
