<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Provider;

use ApiPlatform\Metadata\GetCollection;
use ApiPlatform\Metadata\GraphQl\QueryCollection;
use ApiPlatform\State\Pagination\Pagination;
use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Application\Provider\SocialIdentityCollectionProvider;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Shared\Domain\ValueObject\Uuid;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\AuthorizationUserDto;
use App\User\Application\Resolver\CurrentUserIdentityResolver;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Bundle\SecurityBundle\Security;

final class SocialIdentityCollectionProviderTest extends UnitTestCase
{
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->userId = $this->faker->uuid();
    }

    public function testProvidesExactlyTheCallersLinkedProviders(): void
    {
        $this->identities->expects($this->once())
            ->method('findByUserId')
            ->with($this->userId)
            ->willReturn([$this->createIdentity('github'), $this->createIdentity('google')]);

        $result = $this->createProvider()->provide(new QueryCollection());

        $items = iterator_to_array($result);
        $this->assertCount(2, $items);
        $this->assertContainsOnlyInstancesOf(SocialIdentityPayload::class, $items);
        $this->assertSame(
            ['github', 'google'],
            array_map(
                static fn (SocialIdentityPayload $item): string => $item->getProvider(),
                $items
            )
        );
        $this->assertSame(2.0, $result->getTotalItems());
    }

    public function testProvidesAnEmptyCollectionWhenNothingIsLinked(): void
    {
        $this->identities->method('findByUserId')->willReturn([]);

        $result = $this->createProvider()->provide(new QueryCollection());

        $this->assertSame([], iterator_to_array($result));
    }

    public function testProvidesTheRequestedPageOnly(): void
    {
        $this->identities->method('findByUserId')->willReturn([
            $this->createIdentity('github'),
            $this->createIdentity('google'),
            $this->createIdentity('facebook'),
        ]);

        $result = $this->createProvider()->provide(
            new GetCollection(paginationItemsPerPage: 2),
            [],
            ['filters' => ['page' => 2]],
        );

        $items = iterator_to_array($result);
        $this->assertSame(
            ['facebook'],
            array_map(
                static fn (SocialIdentityPayload $item): string => $item->getProvider(),
                $items
            )
        );
        $this->assertSame(3.0, $result->getTotalItems());
    }

    private function createIdentity(string $provider): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            OAuthProvider::fromString($provider),
            $this->faker->numerify('######'),
            $this->userId,
            new DateTimeImmutable(),
        );
    }

    private function createProvider(): SocialIdentityCollectionProvider
    {
        $security = $this->createMock(Security::class);
        $security->method('getUser')->willReturn(new AuthorizationUserDto(
            $this->faker->safeEmail(),
            $this->faker->name(),
            $this->faker->password(),
            new Uuid($this->userId),
            true
        ));

        return new SocialIdentityCollectionProvider(
            $this->identities,
            new SocialIdentityPayloadFactory(),
            new CurrentUserIdentityResolver($security),
            new Pagination(),
        );
    }
}
