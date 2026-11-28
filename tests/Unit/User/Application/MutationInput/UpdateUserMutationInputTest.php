<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MutationInput;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\MutationInput\UpdateUserMutationInput;

final class UpdateUserMutationInputTest extends UnitTestCase
{
    public function testConstructWithAllDataAndNoValidationGroups(): void
    {
        $password = $this->faker->password();
        $initials = $this->faker->name();
        $email = $this->faker->email();
        $newPassword = $this->faker->password();

        $input = new UpdateUserMutationInput(
            $password,
            $initials,
            $email,
            $newPassword
        );

        $this->assertEquals($password, $input->password);
        $this->assertEquals($initials, $input->initials);
        $this->assertEquals($email, $input->email);
        $this->assertEquals($newPassword, $input->newPassword);
        $this->assertNull($input->userId);
    }

    public function testConstructCarriesTheUpdatedUserId(): void
    {
        $userId = $this->faker->uuid();

        $input = new UpdateUserMutationInput(userId: $userId);

        $this->assertSame($userId, $input->userId);
        $this->assertSame($userId, $input->currentUserId());
    }
}
