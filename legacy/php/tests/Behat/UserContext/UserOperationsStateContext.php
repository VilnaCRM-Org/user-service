<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserContext;

use App\Tests\Behat\UserContext\Input\CreateUserBatchInput;
use Behat\Behat\Context\Context;
use Behat\Behat\Hook\Scope\BeforeScenarioScope;
use Faker\Factory;
use RuntimeException;

final class UserOperationsStateContext implements Context
{
    public function __construct(private UserOperationsState $state)
    {
    }

    /**
     * @BeforeScenario
     */
    public function resetUserOperationsState(BeforeScenarioScope $scope): void
    {
        $this->state->reset();
    }

    /**
     * @Given with :count generated users in the batch
     */
    public function addGeneratedUsersToBatch(int $count): void
    {
        $input = $this->state->requestBody;

        if (!$input instanceof CreateUserBatchInput) {
            throw new RuntimeException('Call "sending a batch of users" first.');
        }

        $faker = Factory::create();

        for ($index = 0; $index < $count; $index++) {
            $input->addUser([
                'email' => $index . $faker->unique()->safeEmail(),
                'initials' => 'name surname',
                'password' => 'passWORD1',
            ]);
        }
    }
}
