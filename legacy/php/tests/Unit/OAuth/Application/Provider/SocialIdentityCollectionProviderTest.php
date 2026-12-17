<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Provider;

use ApiPlatform\Metadata\GetCollection;
use ApiPlatform\Metadata\GraphQl\QueryCollection;
use ApiPlatform\State\Pagination\Pagination;
use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Application\Provider\SocialIdentityCollectionProvider;

final class SocialIdentityCollectionProviderTest extends SocialIdentityProviderTestCase
{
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

        $items = iterator_to_array($result, false);
        $this->assertSame(
            ['facebook'],
            array_map(
                static fn (SocialIdentityPayload $item): string => $item->getProvider(),
                $items
            )
        );
        $this->assertSame(3.0, $result->getTotalItems());
    }

    private function createProvider(): SocialIdentityCollectionProvider
    {
        return new SocialIdentityCollectionProvider(
            $this->identities,
            new SocialIdentityPayloadFactory(),
            $this->createCurrentUserResolver(),
            new Pagination(),
        );
    }
}
