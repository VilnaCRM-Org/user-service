<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

use DateTimeInterface;

final class UserTimedOutException extends DomainException
{
    public const ERROR_CODE = 'CONFIRMATION_RESEND_TOO_SOON';

    public function __construct(
        private readonly \DateTimeImmutable $timeOutTill
    ) {
        parent::__construct(
            'Cannot send new email till ' .
            $this->timeOutTill->format(DateTimeInterface::ATOM)
        );
    }

    /**
     * @psalm-return 'CONFIRMATION_RESEND_TOO_SOON'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{retryAt: string}
     */
    #[\Override]
    public function getErrorExtensions(): array
    {
        return ['retryAt' => $this->timeOutTill->format(
            DateTimeInterface::ATOM
        ),
        ];
    }

    /**
     * @psalm-return 'error.user-timed-out'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.user-timed-out';
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{datetime: string}
     */
    #[\Override]
    public function getTranslationArgs(): array
    {
        return ['datetime' => $this->timeOutTill->format(
            DateTimeInterface::ATOM
        ),
        ];
    }
}
