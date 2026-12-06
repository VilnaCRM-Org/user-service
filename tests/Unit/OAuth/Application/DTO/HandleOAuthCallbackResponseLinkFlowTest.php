<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\DTO;

use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\Tests\Unit\UnitTestCase;
use InvalidArgumentException;
use PHPUnit\Framework\Attributes\DataProvider;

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

    /**
     * @return iterable<string, array{bool, ?string, ?string, ?string}>
     */
    public static function sessionCarryingArguments(): iterable
    {
        yield 'two factor' => [true, null, null, null];
        yield 'access token' => [false, 'access', null, null];
        yield 'refresh token' => [false, null, 'refresh', null];
        yield 'pending session' => [false, null, null, 'pending'];
    }

    #[DataProvider('sessionCarryingArguments')]
    public function testALinkResultCannotBeCombinedWithASession(
        bool $twoFactor,
        ?string $accessToken,
        ?string $refreshToken,
        ?string $pendingSessionId,
    ): void {
        $this->expectException(InvalidArgumentException::class);

        new HandleOAuthCallbackResponse(
            $twoFactor,
            $accessToken,
            $refreshToken,
            $pendingSessionId,
            'linked'
        );
    }
}
