<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Transformer;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\MutationInput\UpdateUserMutationInput;
use App\User\Application\Transformer\UpdateUserMutationInputTransformer;
use Faker\Factory;

final class UpdateUserMutationInputTransformerTest extends UnitTestCase
{
    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->faker = Factory::create();
    }

    public function testTransformWithAllFields(): void
    {
        $password = $this->faker->password();
        $initials = $this->faker->name();
        $email = $this->faker->email();
        $newPassword = $this->faker->password();

        $args = [
            'email' => $email,
            'password' => $password,
            'initials' => $initials,
            'newPassword' => $newPassword,
        ];

        $transformer = new UpdateUserMutationInputTransformer();
        $input = $transformer->transform($args);

        $this->assertInstanceOf(UpdateUserMutationInput::class, $input);
        $this->assertEquals($password, $input->password);
        $this->assertEquals($initials, $input->initials);
        $this->assertEquals($email, $input->email);
        $this->assertEquals($newPassword, $input->newPassword);
    }

    public function testTransformWithMissingFields(): void
    {
        $email = $this->faker->email();
        $newPassword = $this->faker->password();

        $args = [
            'email' => $email,
            'newPassword' => $newPassword,
        ];

        $transformer = new UpdateUserMutationInputTransformer();
        $input = $transformer->transform($args);

        $this->assertInstanceOf(UpdateUserMutationInput::class, $input);
        $this->assertNull($input->password);
        $this->assertNull($input->initials);
        $this->assertEquals($email, $input->email);
        $this->assertEquals($newPassword, $input->newPassword);
    }

    public function testTransformCarriesTheTwoFactorCode(): void
    {
        $transformer = new UpdateUserMutationInputTransformer();

        $input = $transformer->transform(['twoFactorCode' => '123456']);
        $this->assertSame('123456', $input->twoFactorCode);
        $this->assertNull($transformer->transform([])->twoFactorCode);
    }

    public function testTransformCarriesTheUpdatedUserId(): void
    {
        $userId = $this->faker->uuid();

        $transformer = new UpdateUserMutationInputTransformer();
        $input = $transformer->transform([], $userId);

        $this->assertSame($userId, $input->userId);
    }

    public function testTransformWithoutUserIdLeavesItNull(): void
    {
        $transformer = new UpdateUserMutationInputTransformer();

        $this->assertNull($transformer->transform([])->userId);
    }

    public function testTransformWithEmptyStrings(): void
    {
        $transformer = new UpdateUserMutationInputTransformer();
        $input = $transformer->transform([]);

        $this->assertInstanceOf(UpdateUserMutationInput::class, $input);
        $this->assertNull($input->password);
        $this->assertNull($input->initials);
        $this->assertNull($input->email);
        $this->assertNull($input->newPassword);
    }
}
