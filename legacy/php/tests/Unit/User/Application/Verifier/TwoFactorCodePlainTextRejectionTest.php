<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Verifier;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Validator\TOTPValidatorInterface;
use App\User\Application\Validator\TwoFactorCodeValidator;
use App\User\Domain\Contract\TwoFactorSecretEncryptorInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\RecoveryCodeRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

/**
 * A stored TOTP secret that does not decrypt (for example a plain-text one stored before
 * encryption existed) must never be used as a secret: every check fails closed.
 */
final class TwoFactorCodePlainTextRejectionTest extends UnitTestCase
{
    private TOTPValidatorInterface&MockObject $totpVerifier;
    private UserRepositoryInterface&MockObject $userRepository;
    private User&MockObject $user;
    private TwoFactorCodeValidator $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $encryptor = $this->createMock(TwoFactorSecretEncryptorInterface::class);
        $encryptor->expects($this->once())
            ->method('decrypt')
            ->willThrowException(new \RuntimeException('Failed to decrypt secret.'));
        $this->totpVerifier = $this->createMock(TOTPValidatorInterface::class);
        $this->totpVerifier->expects($this->never())->method('resolveAcceptedTimestep');
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->userRepository->expects($this->never())->method('save');
        $this->user = $this->createMock(User::class);
        $this->user->method('getTwoFactorSecret')
            ->willReturn($this->faker->regexify('[A-Z2-7]{32}'));
        $this->user->expects($this->never())->method('recordAcceptedTotpTimestep');

        $this->validator = new TwoFactorCodeValidator(
            $this->totpVerifier,
            $encryptor,
            $this->createMock(RecoveryCodeRepositoryInterface::class),
            $this->userRepository,
        );
    }

    public function testSignInTotpCheckIsRejected(): void
    {
        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage(User::TWO_FACTOR_CODE_INVALID_MESSAGE);

        $this->validator->verifyTotpOrFail($this->user, '123456');
    }

    public function testCombinedTotpOrRecoveryCheckIsRejected(): void
    {
        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage(User::TWO_FACTOR_CODE_INVALID_MESSAGE);

        $this->validator->verifyAndConsumeOrFail($this->user, '123456');
    }

    public function testSetupConfirmationIsRejected(): void
    {
        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage(User::TWO_FACTOR_CODE_INVALID_MESSAGE);

        $this->validator->verifyTotpForSetupOrFail($this->user, '123456');
    }

    public function testNoSecondFactorMethodIsResolved(): void
    {
        $this->assertNull($this->validator->verifyAndResolveMethod($this->user, '123456'));
    }
}
