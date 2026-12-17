<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Provider;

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

abstract class SocialIdentityProviderTestCase extends UnitTestCase
{
    protected SocialIdentityRepositoryInterface&MockObject $identities;
    protected string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->userId = $this->faker->uuid();
    }

    protected function createIdentity(string $provider): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            OAuthProvider::fromString($provider),
            $this->faker->numerify('######'),
            $this->userId,
            new DateTimeImmutable(),
        );
    }

    protected function createCurrentUserResolver(): CurrentUserIdentityResolver
    {
        $security = $this->createMock(Security::class);
        $security->method('getUser')->willReturn(new AuthorizationUserDto(
            $this->faker->safeEmail(),
            $this->faker->name(),
            $this->faker->password(),
            new Uuid($this->userId),
            true
        ));

        return new CurrentUserIdentityResolver($security);
    }
}
