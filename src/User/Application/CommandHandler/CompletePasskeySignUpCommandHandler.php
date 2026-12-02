<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\CompletePasskeySignUpCommand;
use App\User\Application\DTO\PasskeyAuthenticationResult;
use App\User\Application\Factory\PasskeyCredentialFactory;
use App\User\Application\Resolver\PasskeyChallengeResolver;
use App\User\Application\Resolver\PasskeyCredentialResolver;
use App\User\Application\Service\PasskeySignUpIssuer;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use DateTimeImmutable;

final readonly class CompletePasskeySignUpCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private PasskeyChallengeResolver $challengeResolver,
        private PasskeyCredentialValidatorInterface $credentialValidator,
        private PasskeyCredentialFactory $credentialFactory,
        private PasskeyCredentialResolver $credentialResolver,
        private PasskeySignUpIssuer $signUpIssuer
    ) {
    }

    public function __invoke(CompletePasskeySignUpCommand $command): void
    {
        $challenge = $this->challengeResolver->resolveSignup($command->challengeId);
        $this->challengeResolver->assertSignupChallengeIsComplete($challenge);
        $this->signUpIssuer->assertEmailIsAvailable($challenge);

        $now = new DateTimeImmutable();
        $user = $this->signUpIssuer->createUser($challenge);
        $credential = $this->createCredential($challenge, $command, $user, $now);

        $command->setResponse($this->saveSignupAndIssueAuthentication(
            $user,
            $challenge,
            $credential,
            $command,
            $now
        ));
    }

    private function saveSignupAndIssueAuthentication(
        User $user,
        PasskeyChallenge $challenge,
        PasskeyCredential $credential,
        CompletePasskeySignUpCommand $command,
        DateTimeImmutable $now
    ): PasskeyAuthenticationResult {
        return $this->credentialResolver->saveUniqueAndRun(
            $credential,
            fn (): PasskeyAuthenticationResult => $this->issueAuthentication(
                $user,
                $challenge,
                $command,
                $now
            )
        );
    }

    private function issueAuthentication(
        User $user,
        PasskeyChallenge $challenge,
        CompletePasskeySignUpCommand $command,
        DateTimeImmutable $now
    ): PasskeyAuthenticationResult {
        return $this->signUpIssuer->persistUserAndIssueAuthentication(
            $user,
            $challenge,
            $command,
            $now
        );
    }

    private function createCredential(
        PasskeyChallenge $challenge,
        CompletePasskeySignUpCommand $command,
        User $user,
        DateTimeImmutable $now
    ): PasskeyCredential {
        return $this->credentialFactory->create(
            $user->getId(),
            $this->credentialValidator->verifyAttestation($challenge, $command->credential),
            $command->label,
            $now
        );
    }
}
