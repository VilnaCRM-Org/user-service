<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Entity;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;

final class UnlinkedSocialIdentityTest extends UnitTestCase
{
    public function testExposesConstructorValues(): void
    {
        $id = $this->faker->uuid();
        $provider = OAuthProvider::fromString('github');
        $providerId = $this->faker->numerify('######');
        $userId = $this->faker->uuid();
        $unlinkedAt = new DateTimeImmutable('-1 minute');

        $tombstone = new UnlinkedSocialIdentity(
            $id,
            $provider,
            $providerId,
            $userId,
            $unlinkedAt,
        );

        $this->assertSame($id, $tombstone->getId());
        $this->assertSame($provider, $tombstone->getProvider());
        $this->assertSame($providerId, $tombstone->getProviderId());
        $this->assertSame($userId, $tombstone->getUserId());
        $this->assertSame($unlinkedAt, $tombstone->getUnlinkedAt());
    }
}
