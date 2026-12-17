<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MutationInput;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\MutationInput\SetPasswordMutationInput;

final class SetPasswordMutationInputTest extends UnitTestCase
{
    public function testConstructWithPasswordAndTwoFactorCode(): void
    {
        $password = $this->faker->password();

        $input = new SetPasswordMutationInput($password, '123456');

        $this->assertSame($password, $input->newPassword);
        $this->assertSame('123456', $input->twoFactorCode);
    }

    public function testConstructWithoutArguments(): void
    {
        $input = new SetPasswordMutationInput();

        $this->assertNull($input->newPassword);
        $this->assertNull($input->twoFactorCode);
    }
}
