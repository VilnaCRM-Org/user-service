<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;

abstract class PasskeySignInCommandHandlerTestCase extends PasskeyCommandHandlerTestCase
{
    protected PendingTwoFactorRepositoryInterface&MockObject $pendingTwoFactorRepository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->pendingTwoFactorRepository = $this->createMock(
            PendingTwoFactorRepositoryInterface::class
        );
    }

    protected function createSupport(): PasskeySignInCommandHandlerTestSupport
    {
        return new PasskeySignInCommandHandlerTestSupport(
            $this->userRepository,
            $this->credentialRepository,
            $this->challengeRepository,
            $this->idFactory,
            $this->credentialValidator,
            $this->sessionFactory,
            $this->pendingTwoFactorRepository,
            $this->signInPublisher,
            $this->objects
        );
    }

    /**
     * @param array<string, scalar|array|null> $credentialPayload
     */
    protected function expectCredentialLookup(
        array $credentialPayload,
        string $credentialId,
        PasskeyCredential $storedCredential
    ): void {
        $this->credentialValidator->expects($this->once())
            ->method('extractCredentialId')
            ->with($credentialPayload)
            ->willReturn($credentialId);
        $this->credentialRepository->expects($this->once())
            ->method('findByCredentialId')
            ->with($credentialId)
            ->willReturn($storedCredential);
    }

    protected function expectCredentialSaved(PasskeyCredential $storedCredential): void
    {
        $this->credentialRepository->expects($this->once())
            ->method('recordUsage')
            ->with($storedCredential, $this->objects->credential('credentialRecord'))
            ->willReturn(true);
    }
}
