<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Provider;

use ApiPlatform\Metadata\GraphQl\Query;
use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Application\Provider\SocialIdentityItemProvider;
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

final class SocialIdentityItemProviderTest extends UnitTestCase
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

    public function testProvidesTheCallersOwnLinkedProvider(): void
    {
        $this->expectLookup('github', $this->createIdentity('github'));

        $payload = $this->createProvider()->provide(new Query(), ['id' => 'github']);

        $this->assertSame('github', $payload?->getProvider());
    }

    public function testTheIdIsNormalisedLikeEveryOtherProviderName(): void
    {
        $this->expectLookup('github', $this->createIdentity('github'));

        $this->assertNotNull(
            $this->createProvider()->provide(new Query(), ['id' => 'GitHub'])
        );
    }

    public function testReadsTheIdOfAGraphQlIri(): void
    {
        $this->expectLookup('google', $this->createIdentity('google'));

        $payload = $this->createProvider()->provide(
            new Query(),
            [],
            ['args' => ['id' => '/api/social_identities/google']]
        );

        $this->assertSame('google', $payload?->getProvider());
    }

    public function testAProviderOfAnotherUserResolvesToNull(): void
    {
        $this->expectLookup('github', null);

        $this->assertNull(
            $this->createProvider()->provide(new Query(), ['id' => 'github'])
        );
    }

    public function testWithoutAnIdNothingIsRead(): void
    {
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');

        $this->assertNull($this->createProvider()->provide(new Query()));
    }

    public function testANonTextualIdNothingIsRead(): void
    {
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');

        $this->assertNull($this->createProvider()->provide(new Query(), ['id' => 42]));
    }

    public function testNonArrayArgsNothingIsRead(): void
    {
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');

        $this->assertNull(
            $this->createProvider()->provide(new Query(), [], ['args' => 'x'])
        );
    }

    public function testABlankIdResolvesToNullInsteadOfFailing(): void
    {
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');

        $this->assertNull(
            $this->createProvider()->provide(new Query(), ['id' => '  '])
        );
    }

    public function testWithoutAnAuthenticatedUserNothingIsRead(): void
    {
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');

        $security = $this->createMock(Security::class);
        $security->method('getUser')->willReturn(null);
        $provider = new SocialIdentityItemProvider(
            $this->identities,
            new SocialIdentityPayloadFactory(),
            new CurrentUserIdentityResolver($security),
            new OAuthProviderFactory(),
        );

        $this->assertNull($provider->provide(new Query(), ['id' => 'github']));
    }

    private function expectLookup(string $provider, ?SocialIdentity $result): void
    {
        $this->identities->expects($this->once())
            ->method('findByUserIdAndProvider')
            ->with(
                $this->userId,
                $this->callback(
                    static fn (OAuthProvider $actual): bool => (string) $actual === $provider
                )
            )
            ->willReturn($result);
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

    private function createProvider(): SocialIdentityItemProvider
    {
        $security = $this->createMock(Security::class);
        $security->method('getUser')->willReturn(new AuthorizationUserDto(
            $this->faker->safeEmail(),
            $this->faker->name(),
            $this->faker->password(),
            new Uuid($this->userId),
            true
        ));

        return new SocialIdentityItemProvider(
            $this->identities,
            new SocialIdentityPayloadFactory(),
            new CurrentUserIdentityResolver($security),
            new OAuthProviderFactory(),
        );
    }
}
