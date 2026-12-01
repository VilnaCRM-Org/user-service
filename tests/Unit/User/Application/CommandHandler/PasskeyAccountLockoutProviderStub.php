<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\User\Application\Provider\AccountLockoutProviderInterface;

final class PasskeyAccountLockoutProviderStub implements AccountLockoutProviderInterface
{
    /** @var list<string> */
    private array $checkedEmails = [];

    public function __construct(private readonly bool $locked)
    {
    }

    /**
     * @return list<string>
     */
    public function checkedEmails(): array
    {
        return $this->checkedEmails;
    }

    #[\Override]
    public function isLocked(string $email): bool
    {
        $this->checkedEmails[] = $email;

        return $this->locked;
    }

    #[\Override]
    public function recordFailure(string $email): bool
    {
        return false;
    }

    #[\Override]
    public function clearFailures(string $email): void
    {
    }

    #[\Override]
    public function maxAttempts(): int
    {
        return self::MAX_ATTEMPTS;
    }

    #[\Override]
    public function lockoutSeconds(): int
    {
        return self::LOCKOUT_SECONDS;
    }
}
