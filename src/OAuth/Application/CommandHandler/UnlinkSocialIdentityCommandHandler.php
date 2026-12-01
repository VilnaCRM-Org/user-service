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
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;

/**
 * Removes a linked provider from the signed-in user, unless it is the last
 * way the user can sign in. The order is recent sign-in, unlink guards, second
 * factor, so a refused unlink never consumes a second-factor or recovery code.
 * A known password or a registered passkey is another way to sign in; an account
 * whose password state is still unknown (not yet backfilled) is treated as having
 * no known password, so it can never lock itself out.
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
        private PasskeyCredentialRepositoryInterface $passkeyCredentials,
    ) {
    }

    public function __invoke(UnlinkSocialIdentityCommand $command): void
    {
        $user = $this->userRepository->findById($command->userId);
        if (!$user instanceof User) {
            throw new UserNotFoundException();
        }

        $this->stepUpValidator->assertRecentSignIn($command->sessionId);
        $hasOtherSignIn = $this->hasNonSocialSignIn($user);
        $identity = $this->socialIdentityUnlinker->assertUnlinkable(
            $command->userId,
            $command->provider,
            $hasOtherSignIn,
        );
        $this->stepUpValidator->assertSecondFactor($user, $command->twoFactorCode);

        $provider = $this->socialIdentityUnlinker->unlink($identity, $hasOtherSignIn);

        $this->oAuthPublisher->publishSocialIdentityUnlinked(
            $command->userId,
            $provider,
            $command->sessionId,
        );
    }

    private function hasNonSocialSignIn(User $user): bool
    {
        return $user->isPasswordKnown()
            || count($this->passkeyCredentials->findByUserId($user->getId())) > 0;
    }
}
