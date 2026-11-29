<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Collection\OAuthProviderCollection;
use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\CommandHandler\HandleOAuthCallbackCommandHandler;
use App\OAuth\Application\CommandHandler\OAuthCallbackTwoFactorHandler;
use App\OAuth\Application\CommandHandler\OAuthLinkCallbackHandler;
use App\OAuth\Application\Provider\OAuthProviderInterface;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Application\Resolver\OAuthUserResolverInterface;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Exception\MissingOAuthParametersException;
use App\OAuth\Domain\Repository\OAuthStateRepositoryInterface;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Domain\Factory\PendingTwoFactorFactory;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;

/**
 * The user refused the consent screen: a link flow ends as "cancelled", a
 * sign-in flow keeps answering with the missing-parameters problem.
 */
final class HandleOAuthCallbackCommandHandlerProviderDenialTest extends UnitTestCase
{
    public function testADeniedLinkFlowEndsAsCancelledAndTouchesNothing(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->createMock(OAuthProviderInterface::class);
        $provider->expects($this->never())->method('exchangeCode');
        $sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $sessions->expects($this->never())->method('findById');
        $publisher = $this->createMock(OAuthPublisherInterface::class);
        $publisher->expects($this->never())->method('publishSocialIdentityLinked');
        $command = $this->createCommand();

        $this->createHandler($provider, $sessions, $publisher, $userId)
            ->__invoke($command);

        $response = $command->getResponse();
        $this->assertTrue($response->isLinkFlow());
        $this->assertSame('cancelled', $response->getLinkResult());
        $this->assertNull($response->getAccessToken());
    }

    public function testADeniedSignInFlowIsStillRejectedAsMissingParameters(): void
    {
        $provider = $this->createMock(OAuthProviderInterface::class);
        $provider->expects($this->never())->method('exchangeCode');
        $this->expectException(MissingOAuthParametersException::class);

        $this->createHandler(
            $provider,
            $this->createMock(AuthSessionRepositoryInterface::class),
            $this->createMock(OAuthPublisherInterface::class),
            null,
        )->__invoke($this->createCommand());
    }

    private function createCommand(): HandleOAuthCallbackCommand
    {
        return new HandleOAuthCallbackCommand(
            'github',
            '',
            'state',
            'binding',
            '127.0.0.1',
            'agent',
            true,
        );
    }

    private function createHandler(
        OAuthProviderInterface $provider,
        AuthSessionRepositoryInterface $sessions,
        OAuthPublisherInterface $publisher,
        ?string $linkUserId,
    ): HandleOAuthCallbackCommandHandler {
        $provider->method('getProvider')->willReturn(new OAuthProvider('github'));
        $registry = new OAuthProviderRegistry(new OAuthProviderCollection($provider));
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $state = $this->createMock(OAuthStateRepositoryInterface::class);
        $state->expects($this->once())->method('validateAndConsume')->willReturn(
            new OAuthStatePayload(
                'github',
                'verifier',
                hash('sha256', 'binding'),
                'https://api.example.test/callback',
                new DateTimeImmutable(),
                $linkUserId,
                $linkUserId === null ? null : 'session-id',
            )
        );
        $userResolver = $this->createMock(OAuthUserResolverInterface::class);
        $userResolver->expects($this->never())->method('resolve');

        return new HandleOAuthCallbackCommandHandler(
            $registry,
            $state,
            $userResolver,
            $this->createMock(IssuedSessionFactoryInterface::class),
            $publisher,
            new OAuthCallbackTwoFactorHandler(
                $this->createMock(PendingTwoFactorRepositoryInterface::class),
                new PendingTwoFactorFactory(),
                $idFactory,
            ),
            new OAuthLinkCallbackHandler(
                $registry,
                new SocialIdentityLinker(
                    $this->createMock(SocialIdentityRepositoryInterface::class),
                    $idFactory,
                    $this->createMock(UnlinkedSocialIdentityRepositoryInterface::class),
                    $this->createMock(UserRepositoryInterface::class),
                ),
                $publisher,
                $sessions,
            ),
        );
    }
}
