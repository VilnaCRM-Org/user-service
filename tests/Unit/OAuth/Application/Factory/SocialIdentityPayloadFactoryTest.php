<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Factory;

use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;
use Symfony\Component\Serializer\Normalizer\ObjectNormalizer;

final class SocialIdentityPayloadFactoryTest extends UnitTestCase
{
    public function testCreateExposesOnlyProviderAndTimestamps(): void
    {
        $createdAt = new DateTimeImmutable('2026-01-02T03:04:05+00:00');
        $lastUsedAt = new DateTimeImmutable('2026-02-03T04:05:06+00:00');
        $identity = new SocialIdentity(
            $this->faker->uuid(),
            OAuthProvider::fromString('github'),
            'provider-account-id-that-must-not-leak',
            $this->faker->uuid(),
            $createdAt,
        );
        $identity->touchLastUsed($lastUsedAt);

        $payload = (new SocialIdentityPayloadFactory())->create($identity);

        $this->assertSame('github', $payload->getId());
        $this->assertSame('github', $payload->getProvider());
        $this->assertSame('2026-01-02T03:04:05+00:00', $payload->getCreatedAt());
        $this->assertSame('2026-02-03T04:05:06+00:00', $payload->getLastUsedAt());
        $this->assertStringNotContainsString(
            'provider-account-id-that-must-not-leak',
            (string) json_encode((new ObjectNormalizer())->normalize($payload))
        );
        $this->assertEqualsCanonicalizing(
            ['id', 'provider', 'createdAt', 'lastUsedAt'],
            array_keys((new ObjectNormalizer())->normalize($payload))
        );
    }
}
