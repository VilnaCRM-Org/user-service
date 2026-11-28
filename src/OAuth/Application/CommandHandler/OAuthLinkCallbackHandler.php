<?php

declare(strict_types=1);

namespace App\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Exception\OAuthEmailUnavailableException;
use App\OAuth\Domain\Exception\OAuthProviderException;
use App\OAuth\Domain\Exception\SocialIdentityException;
use App\OAuth\Domain\Exception\UnverifiedProviderEmailException;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;

/**
 * Finishes a link flow: binds the provider account to the user recorded in
 * the consumed OAuth state, whatever the provider e-mail. It issues no session.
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
            return $e->getErrorCode();
        } catch (OAuthProviderException) {
            return 'provider_unavailable';
        } catch (OAuthEmailUnavailableException) {
            return 'provider_email_unavailable';
        } catch (UnverifiedProviderEmailException) {
            return 'unverified_provider_email';
        }
    }

    private function link(
        string $userId,
        OAuthStatePayload $statePayload,
        HandleOAuthCallbackCommand $command,
    ): void {
        $oAuthProvider = $this->providerRegistry->get($command->provider);
        $accessToken = $oAuthProvider->exchangeCode(
            $command->code,
            $oAuthProvider->supportsPkce() ? $statePayload->codeVerifier : null,
        );
        $providerId = $oAuthProvider->fetchProfile($accessToken)->providerId;
        $provider = $oAuthProvider->getProvider();

        $this->socialIdentityLinker->linkToUser($userId, $provider, $providerId);

        $this->oAuthPublisher->publishSocialIdentityLinked(
            $userId,
            (string) $provider,
        );
    }
}
