<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

/**
 * Base of the refusals raised by the password reset flow. Each one keeps its
 * own stable error code.
 */
abstract class PasswordResetException extends DomainException
{
}
