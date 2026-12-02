<?php

declare(strict_types=1);

namespace App\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Exception\LinkSessionEndedException;
use App\OAuth\Domain\Exception\OAuthProviderException;
use App\OAuth\Domain\Exception\SocialIdentityException;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;

/**
 * Finishes a link flow: binds the provider account to the user recorded in
 * the consumed OAuth state. The session that started the flow must still be
 * alive. Ownership is proven by the single-use state, its session binding and
 * the step-up, and the link is keyed by provider account id alone: only the id
 * is fetched, so an account without a (verified) e-mail links like any other
 * (Facebook and X may report none). It issues no session. A refusal on the provider consent
 * screen never reaches it: `HandleOAuthCallbackDeniedCommandHandler` ends that
 * flow as "cancelled".
 *
 * @psalm-api
 */
final readonly class OAuthLinkCallbackHandler
{
    public const RESULT_LINKED = 'linked';

    public function __construct(
        private OAuthProviderRegistry $providerRegistry,
        private SocialIdentityLinker $socialIdentityLinker,
        private OAuthPublisherInterface $oAuthPublisher,
        private AuthSessionRepositoryInterface $authSessionRepository,
    ) {
    }

    public function handle(
        string $userId,
        OAuthStatePayload $statePayload,
        HandleOAuthCallbackCommand $command,
    ): void {
        $command->setResponse(new HandleOAuthCallbackResponse(
            false,
            null,
            null,
            null,
            $this->resolveResult($userId, $statePayload, $command),
        ));
    }

    private function resolveResult(
        string $userId,
        OAuthStatePayload $statePayload,
        HandleOAuthCallbackCommand $command,
    ): string {
        try {
            $this->link($userId, $statePayload, $command);

            return self::RESULT_LINKED;
        } catch (SocialIdentityException $e) {
            return strtolower($e->getErrorCode());
        } catch (OAuthProviderException) {
            return 'provider_unavailable';
        }
    }

    private function link(
        string $userId,
        OAuthStatePayload $statePayload,
        HandleOAuthCallbackCommand $command,
    ): void {
        $sessionId = $this->assertStartingSessionIsAlive($userId, $statePayload);

        $oAuthProvider = $this->providerRegistry->get($command->provider);
        $accessToken = $oAuthProvider->exchangeCode(
            $command->code,
            $oAuthProvider->supportsPkce() ? $statePayload->codeVerifier : null,
        );
        $providerId = $oAuthProvider->fetchProviderId($accessToken);
        $provider = $oAuthProvider->getProvider();

        $this->socialIdentityLinker->linkToUser(
            $userId,
            $provider,
            $providerId,
        );

        $this->oAuthPublisher->publishSocialIdentityLinked(
            $userId,
            (string) $provider,
            $sessionId,
        );
    }

    /**
     * A sign-out or sign-out-all between the start and the callback must cancel
     * the link: the browser that holds the flow cookie is no longer signed in.
     */
    private function assertStartingSessionIsAlive(
        string $userId,
        OAuthStatePayload $statePayload,
    ): string {
        $sessionId = $statePayload->linkSessionId;
        $session = $sessionId === null
            ? null
            : $this->authSessionRepository->findById($sessionId);

        if (
            $session === null
            || $session->isRevoked()
            || $session->isExpired()
            || $session->getUserId() !== $userId
        ) {
            throw new LinkSessionEndedException();
        }

        return $session->getId();
    }
}
