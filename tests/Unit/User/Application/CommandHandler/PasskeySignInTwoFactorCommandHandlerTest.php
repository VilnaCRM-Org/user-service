<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\User\Application\DTO\PasskeyAuthenticationResult;
use App\User\Application\DTO\VerifiedPasskeyCredential;
use App\User\Application\Factory\ExpiringPendingTwoFactorFactory;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\PendingTwoFactorFactory;
use DateTimeImmutable;
use InvalidArgumentException;

final class PasskeySignInTwoFactorCommandHandlerTest extends PasskeySignInCommandHandlerTestCase
{

    public function testCompleteCreatesPendingTwoFactorForUserWithTwoFactorEnabled(): void
    {
        $user = $this->createTwoFactorUser();
        $challenge = $this->objects->createAuthenticationChallenge($user->getId());
        $storedCredential = $this->objects->createCredential($user->getId());
        $credentialPayload = ['id' => $this->objects->credential('rawCredentialId')];

        $this->expectAuthenticationChallenge($challenge);
        $this->expectCredentialLookup(
            $credentialPayload,
            $storedCredential->getCredentialId(),
            $storedCredential
        );
        $this->expectUserLookup($user);
        $this->expectAssertionVerification($challenge, $credentialPayload, $storedCredential);
        $this->expectCredentialSaved($storedCredential);
        $this->expectPendingTwoFactorSaved();
        $this->expectAuthenticationNotIssued();

        $result = $this->createSupport()->complete($credentialPayload);

        $this->assertPendingTwoFactorResult($result);
    }

    public function testPendingTwoFactorFactoryRejectsInvalidTtl(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('pendingTwoFactorTtlSeconds must be greater than 0.');

        new ExpiringPendingTwoFactorFactory(
            new PendingTwoFactorFactory(),
            $this->idFactory,
            0
        );
    }

    private function createTwoFactorUser(): User
    {
        $user = $this->objects->createUser(
            $this->objects->user('authenticationUserId'),
            $this->objects->user('authenticationEmail')
        );
        $user->setTwoFactorEnabled(true);

        return $user;
    }

    private function expectAuthenticationChallenge(PasskeyChallenge $challenge): void
    {
        $this->challengeRepository->expects($this->once())
            ->method('claimActive')
            ->with(
                $this->objects->token('challengeId'),
                PasskeyChallenge::PURPOSE_AUTHENTICATION,
                self::isInstanceOf(DateTimeImmutable::class)
            )
            ->willReturnCallback(static function (
                string $id,
                string $purpose,
                DateTimeImmutable $consumedAt
            ) use ($challenge): PasskeyChallenge {
                $challenge->consume($consumedAt);

                return $challenge;
            });
        $this->challengeRepository->expects($this->once())->method('delete')->with($challenge);
    }

    /**
     * @param array<string, scalar|array|null> $credentialPayload
     */
    private function expectAssertionVerification(
        PasskeyChallenge $challenge,
        array $credentialPayload,
        PasskeyCredential $storedCredential
    ): void {
        $this->credentialValidator->expects($this->once())
            ->method('verifyAssertion')
            ->with($challenge, $credentialPayload, $storedCredential)
            ->willReturn(new VerifiedPasskeyCredential(
                $storedCredential->getCredentialId(),
                $this->objects->credential('credentialRecord')
            ));
    }

    private function expectAuthenticationNotIssued(): void
    {
        $this->sessionFactory->expects($this->never())->method('create');
        $this->signInPublisher->expects($this->never())->method('publishSignedIn');
    }

    private function assertPendingTwoFactorResult(PasskeyAuthenticationResult $result): void
    {
        self::assertTrue($result->isTwoFactorEnabled());
        self::assertSame($this->objects->token('sessionId'), $result->getPendingSessionId());
    }

    private function expectPendingTwoFactorSaved(): void
    {
        $this->idFactory->expects($this->once())
            ->method('create')
            ->willReturn($this->objects->token('sessionId'));
        $this->pendingTwoFactorRepository->expects($this->once())
            ->method('save')
            ->with(self::callback(function (PendingTwoFactor $pending): bool {
                self::assertSame($this->objects->token('sessionId'), $pending->getId());
                self::assertTrue($pending->isRememberMe());

                return true;
            }));
    }
}
