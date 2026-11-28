<?php

declare(strict_types=1);

namespace App\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\InitiateOAuthCommand;
use App\OAuth\Application\Command\StartSocialLinkCommand;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Validator\SudoModeValidator;

/**
 * Starts the explicit "link a provider" flow of a signed-in user.
 *
 * The authenticated user id is recorded in the OAuth state, which the flow
 * cookie binds to the browser that started the flow. The callback therefore
 * never has to trust a bearer token it cannot receive on a redirect.
 *
 * @psalm-api
 */
final readonly class StartSocialLinkCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private OAuthProviderRegistry $providerRegistry,
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private SudoModeValidator $sudoModeValidator,
        private CommandBusInterface $commandBus,
    ) {
    }

    public function __invoke(StartSocialLinkCommand $command): void
    {
        $this->sudoModeValidator->assertRecentAuthentication($command->sessionId);

        $provider = $this->providerRegistry->get($command->provider)->getProvider();

        $existing = $this->socialIdentityRepository->findByUserIdAndProvider(
            $command->userId,
            $provider,
        );
        if ($existing !== null) {
            throw new ProviderAlreadyLinkedException();
        }

        $initiate = new InitiateOAuthCommand(
            $command->provider,
            $command->redirectUri,
            $command->userId,
        );
        $this->commandBus->dispatch($initiate);

        $command->setResponse($initiate->getResponse());
    }
}
