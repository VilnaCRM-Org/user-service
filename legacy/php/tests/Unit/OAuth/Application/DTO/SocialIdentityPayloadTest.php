<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\DTO;

use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\Tests\Unit\UnitTestCase;

final class SocialIdentityPayloadTest extends UnitTestCase
{
    public function testExposesProviderAsItsIdentifier(): void
    {
        $payload = new SocialIdentityPayload(
            'github',
            '2026-01-01T00:00:00+00:00',
            '2026-01-02T00:00:00+00:00'
        );

        $this->assertSame('github', $payload->getId());
        $this->assertSame('github', $payload->getProvider());
        $this->assertSame('2026-01-01T00:00:00+00:00', $payload->getCreatedAt());
        $this->assertSame('2026-01-02T00:00:00+00:00', $payload->getLastUsedAt());
    }
}
