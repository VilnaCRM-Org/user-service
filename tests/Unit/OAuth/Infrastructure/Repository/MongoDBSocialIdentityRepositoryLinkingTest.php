<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Repository\MongoDBSocialIdentityRepository;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use PHPUnit\Framework\MockObject\MockObject;

final class MongoDBSocialIdentityRepositoryLinkingTest extends UnitTestCase
{
    private DocumentManager&MockObject $documentManager;
    private ManagerRegistry&MockObject $registry;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')
            ->willReturn($this->documentManager);
    }

    public function testDeleteRemovesAndFlushes(): void
    {
        $identity = $this->createIdentity();

        $this->documentManager->expects($this->once())
            ->method('remove')
            ->with($identity);
        $this->documentManager->expects($this->once())
            ->method('flush');

        (new MongoDBSocialIdentityRepository(
            $this->documentManager,
            $this->registry,
        ))->delete($identity);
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
