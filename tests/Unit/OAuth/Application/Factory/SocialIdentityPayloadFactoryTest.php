<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Factory;

use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;
use Symfony\Component\Serializer\Normalizer\ObjectNormalizer;

final class SocialIdentityPayloadFactoryTest extends UnitTestCase
{
    private const PROVIDER_ID = 'provider-account-id-that-must-not-leak';

    public function testCreateExposesTheProviderAndTimestamps(): void
    {
        $payload = $this->createPayload();

        $this->assertSame('github', $payload->getId());
        $this->assertSame('github', $payload->getProvider());
        $this->assertSame('2026-01-02T03:04:05+00:00', $payload->getCreatedAt());
        $this->assertSame('2026-02-03T04:05:06+00:00', $payload->getLastUsedAt());
    }

    public function testCreateNeverExposesTheProviderAccountId(): void
    {
        $normalized = (new ObjectNormalizer())->normalize($this->createPayload());

        $this->assertStringNotContainsString(self::PROVIDER_ID, (string) json_encode($normalized));
        $this->assertEqualsCanonicalizing(
            ['id', 'provider', 'createdAt', 'lastUsedAt'],
            array_keys($normalized)
        );
    }

    private function createPayload(): SocialIdentityPayload
    {
        $identity = new SocialIdentity(
            $this->faker->uuid(),
            OAuthProvider::fromString('github'),
            self::PROVIDER_ID,
            $this->faker->uuid(),
            new DateTimeImmutable('2026-01-02T03:04:05+00:00'),
        );
        $identity->touchLastUsed(new DateTimeImmutable('2026-02-03T04:05:06+00:00'));

        return (new SocialIdentityPayloadFactory())->create($identity);
    }
}
