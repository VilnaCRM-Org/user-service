<?php

declare(strict_types=1);

namespace App\User\Application\Service;

use App\User\Application\DTO\PasskeyAuthenticationResult;
use App\User\Application\Factory\ExpiringPendingTwoFactorFactory;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use DateTimeImmutable;

final readonly class PasskeyTwoFactorHandler
{
    public function __construct(
        private PendingTwoFactorRepositoryInterface $pendingTwoFactorRepository,
        private ExpiringPendingTwoFactorFactory $pendingTwoFactorFactory,
    ) {
    }

    public function handle(
        User $user,
        bool $rememberMe,
        DateTimeImmutable $now
    ): PasskeyAuthenticationResult {
        $pending = $this->pendingTwoFactorFactory->create($user->getId(), $now, $rememberMe);
        $this->pendingTwoFactorRepository->save($pending);

        return new PasskeyAuthenticationResult('', '', $rememberMe, '', $pending->getId());
    }
}
