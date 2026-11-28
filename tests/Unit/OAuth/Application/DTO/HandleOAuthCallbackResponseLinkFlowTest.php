<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\DTO;

use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\Tests\Unit\UnitTestCase;

final class HandleOAuthCallbackResponseLinkFlowTest extends UnitTestCase
{
    public function testLinkResultResponseCarriesNoSession(): void
    {
        $response = new HandleOAuthCallbackResponse(false, null, null, null, 'linked');

        $this->assertTrue($response->isLinkFlow());
        $this->assertSame('linked', $response->getLinkResult());
        $this->assertFalse($response->isTwoFactorEnabled());
        $this->assertNull($response->getAccessToken());
        $this->assertNull($response->getRefreshToken());
        $this->assertNull($response->getPendingSessionId());
    }

    public function testSignInResponsesAreNotLinkFlows(): void
    {
        $response = new HandleOAuthCallbackResponse(
            false,
            $this->faker->sha256(),
            $this->faker->sha256()
        );

        $this->assertFalse($response->isLinkFlow());
        $this->assertNull($response->getLinkResult());
    }
}
