<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MutationInput;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\MutationInput\ConfirmEmailChangeMutationInput;

final class ConfirmEmailChangeMutationInputTest extends UnitTestCase
{
    public function testConstructWithToken(): void
    {
        $token = $this->faker->sha256();

        $input = new ConfirmEmailChangeMutationInput($token);

        $this->assertSame($token, $input->token);
    }

    public function testConstructWithoutToken(): void
    {
        $input = new ConfirmEmailChangeMutationInput();

        $this->assertNull($input->token);
    }
}
