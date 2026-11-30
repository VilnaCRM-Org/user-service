<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserContext;

use App\Tests\Behat\UserContext\Input\RawBodyInput;
use App\Tests\Behat\UserContext\Input\UpdateUserInput;
use Behat\Behat\Context\Context;

/**
 * Request bodies of PATCH /api/users/{id} that carry only what a profile change needs (#518).
 */
final class UserProfileRequestContext implements Context
{
    public function __construct(private readonly UserOperationsState $state)
    {
    }

    /**
     * @Given updating user with initials :initials only
     */
    public function updatingUserInitialsOnly(string $initials): void
    {
        $this->state->requestBody = new UpdateUserInput('', $initials);
    }

    /**
     * @Given updating user with email :email only
     */
    public function updatingUserEmailOnly(string $email): void
    {
        $this->state->requestBody = new UpdateUserInput($email);
    }

    /**
     * @Given updating user with email :email and a valid two-factor code
     */
    public function updatingUserEmailWithTwoFactorCode(string $email): void
    {
        $this->state->requestBody = new UpdateUserInput(
            $email,
            null,
            null,
            null,
            \OTPHP\TOTP::create('JBSWY3DPEHPK3PXP')->now()
        );
    }

    /**
     * @Given updating user with newPassword :newPassword only
     */
    public function updatingUserNewPasswordOnly(string $newPassword): void
    {
        $this->state->requestBody = new UpdateUserInput('', '', '', $newPassword);
    }

    /**
     * The body serializer drops empty strings, so a blank value needs a raw body.
     *
     * @Given updating user with a blank oldPassword
     */
    public function updatingUserWithBlankOldPassword(): void
    {
        $this->state->requestBody = new RawBodyInput('{"oldPassword":""}');
    }
}
