<?php

declare(strict_types=1);

namespace App\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\UnlinkSocialIdentityCommand;
use App\OAuth\Application\Service\SocialIdentityUnlinker;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\UserNotFoundException;
use App\User\Domain\Repository\UserRepositoryInterface;

/**
 * Removes a linked provider from the signed-in user, unless it is the last
 * way the user can sign in. The order is recent sign-in, unlink guards, second
 * factor, so a refused unlink never consumes a second-factor or recovery code.
 * An account whose password state is still unknown (not yet backfilled) is
 * treated as having no known password, so it can never lock itself out.
 *
 * @psalm-api
 */
final readonly class UnlinkSocialIdentityCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private SocialIdentityUnlinker $socialIdentityUnlinker,
        private UserRepositoryInterface $userRepository,
        private StepUpAuthenticationValidator $stepUpValidator,
        private OAuthPublisherInterface $oAuthPublisher,
    ) {
    }

    public function __invoke(UnlinkSocialIdentityCommand $command): void
    {
        $user = $this->userRepository->findById($command->userId);
        if (!$user instanceof User) {
            throw new UserNotFoundException();
        }

        $this->stepUpValidator->assertRecentSignIn($command->sessionId);
        $this->socialIdentityUnlinker->assertUnlinkable(
            $command->userId,
            $command->provider,
            $user->isPasswordKnown(),
        );
        $this->stepUpValidator->assertSecondFactor($user, $command->twoFactorCode);

        $provider = $this->socialIdentityUnlinker->unlink(
            $command->userId,
            $command->provider,
            $user->isPasswordKnown(),
        );

        $this->oAuthPublisher->publishSocialIdentityUnlinked(
            $command->userId,
            $provider,
            $command->sessionId,
        );
    }
}
