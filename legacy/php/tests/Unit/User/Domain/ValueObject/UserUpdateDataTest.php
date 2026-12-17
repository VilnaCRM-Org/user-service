<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\ValueObject;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\ValueObject\UserUpdate;

final class UserUpdateDataTest extends UnitTestCase
{
    public function testCreate(): void
    {
        $email = $this->faker->email();
        $initials = $this->faker->name();
        $oldPassword = $this->faker->password();
        $newPassword = $this->faker->password();

        $updateData = new UserUpdate(
            $email,
            $initials,
            $newPassword,
            $oldPassword,
        );

        $this->assertEquals($email, $updateData->newEmail);
        $this->assertEquals($initials, $updateData->newInitials);
        $this->assertEquals($newPassword, $updateData->newPassword);
        $this->assertEquals($oldPassword, $updateData->oldPassword);
    }

    public function testChangesPassword(): void
    {
        $this->assertFalse((new UserUpdate('a@b.co', 'AB'))->changesPassword());
        $same = new UserUpdate('a@b.co', 'AB', 'Same1pass', 'Same1pass');
        $this->assertFalse($same->changesPassword());
        $changed = new UserUpdate('a@b.co', 'AB', 'New1pass', 'Old1pass');
        $this->assertTrue($changed->changesPassword());
        $this->assertTrue((new UserUpdate('a@b.co', 'AB', 'New1pass'))->changesPassword());
    }

    public function testOptionalFieldsDefaultToNull(): void
    {
        $update = new UserUpdate('a@b.co', 'AB', null, null, '123456');

        $this->assertNull($update->newPassword);
        $this->assertNull($update->oldPassword);
        $this->assertSame('123456', $update->twoFactorCode);
    }
}
