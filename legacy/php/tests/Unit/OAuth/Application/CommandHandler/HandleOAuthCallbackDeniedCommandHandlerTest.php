<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\HandleOAuthCallbackDeniedCommand;
use App\OAuth\Application\CommandHandler\HandleOAuthCallbackDeniedCommandHandler;
use App\OAuth\Domain\Exception\MissingOAuthParametersException;
use App\OAuth\Domain\Repository\OAuthStateRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;

/**
 * The user refused the consent screen: a link flow ends as "cancelled", a
 * sign-in flow keeps answering with the missing-parameters problem.
 */
final class HandleOAuthCallbackDeniedCommandHandlerTest extends UnitTestCase
{
    public function testADeniedLinkFlowEndsAsCancelled(): void
    {
        $command = new HandleOAuthCallbackDeniedCommand('github', 'state', 'binding');

        $this->createHandler($this->faker->uuid())->__invoke($command);

        $response = $command->getResponse();
        $this->assertTrue($response->isLinkFlow());
        $this->assertSame('cancelled', $response->getLinkResult());
        $this->assertFalse($response->isTwoFactorEnabled());
        $this->assertNull($response->getAccessToken());
        $this->assertNull($response->getRefreshToken());
        $this->assertNull($response->getPendingSessionId());
    }

    public function testADeniedSignInFlowIsStillRejectedAsMissingParameters(): void
    {
        $this->expectException(MissingOAuthParametersException::class);

        $this->createHandler(null)->__invoke(
            new HandleOAuthCallbackDeniedCommand('github', 'state', 'binding')
        );
    }

    private function createHandler(?string $linkUserId): HandleOAuthCallbackDeniedCommandHandler
    {
        $state = $this->createMock(OAuthStateRepositoryInterface::class);
        $state->expects($this->once())
            ->method('validateAndConsume')
            ->with('state', 'github', 'binding')
            ->willReturn(new OAuthStatePayload(
                'github',
                'verifier',
                hash('sha256', 'binding'),
                'https://api.example.test/callback',
                new DateTimeImmutable(),
                $linkUserId,
                $linkUserId === null ? null : 'session-id',
            ));

        return new HandleOAuthCallbackDeniedCommandHandler($state);
    }
}
