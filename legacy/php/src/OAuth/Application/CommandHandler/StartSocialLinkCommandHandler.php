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
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\UserNotFoundException;
use App\User\Domain\Repository\UserRepositoryInterface;

/**
 * Starts the explicit "link a provider" flow of a signed-in user.
 *
 * The authenticated user id is recorded in the OAuth state, which the flow
 * cookie binds to the browser that started the flow. The session id is
 * recorded too, so a sign-out between start and callback cancels the link.
 * A recent sign-in and, when enabled, the second factor are required. The
 * callback therefore never has to trust a bearer token it cannot receive on a
 * redirect. The order is recent sign-in, cheap guards, second factor.
 *
 * @psalm-api
 */
final readonly class StartSocialLinkCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private OAuthProviderRegistry $providerRegistry,
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private StepUpAuthenticationValidator $stepUpValidator,
        private UserRepositoryInterface $userRepository,
        private CommandBusInterface $commandBus,
    ) {
    }

    public function __invoke(StartSocialLinkCommand $command): void
    {
        $user = $this->findUser($command->userId);
        $this->stepUpValidator->assertRecentSignIn($command->sessionId);
        $this->assertNotLinked($command);
        $this->stepUpValidator->assertSecondFactor($user, $command->twoFactorCode);

        $initiate = new InitiateOAuthCommand(
            $command->provider,
            $command->redirectUri,
            $command->userId,
            $command->sessionId,
        );
        $this->commandBus->dispatch($initiate);

        $command->setResponse($initiate->getResponse());
    }

    /**
     * The cheap refusals run before the second factor is checked, so a start
     * that cannot succeed never consumes a TOTP or recovery code.
     */
    private function assertNotLinked(StartSocialLinkCommand $command): void
    {
        $provider = $this->providerRegistry->get($command->provider)->getProvider();
        $existing = $this->socialIdentityRepository->findByUserIdAndProvider(
            $command->userId,
            $provider,
        );
        if ($existing !== null) {
            throw new ProviderAlreadyLinkedException();
        }
    }

    private function findUser(string $userId): User
    {
        $user = $this->userRepository->findById($userId);

        return $user instanceof User ? $user : throw new UserNotFoundException();
    }
}
