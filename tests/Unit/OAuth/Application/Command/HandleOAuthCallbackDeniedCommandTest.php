<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Command;

use App\OAuth\Application\Command\HandleOAuthCallbackDeniedCommand;
use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\Tests\Unit\UnitTestCase;

final class HandleOAuthCallbackDeniedCommandTest extends UnitTestCase
{
    public function testConstructSetsProperties(): void
    {
        $provider = $this->faker->word();
        $state = $this->faker->sha256();
        $flowBindingToken = $this->faker->sha256();

        $command = new HandleOAuthCallbackDeniedCommand($provider, $state, $flowBindingToken);

        $this->assertSame($provider, $command->provider);
        $this->assertSame($state, $command->state);
        $this->assertSame($flowBindingToken, $command->flowBindingToken);
    }

    public function testSetAndGetResponse(): void
    {
        $command = new HandleOAuthCallbackDeniedCommand('github', 'state', 'binding');
        $response = new HandleOAuthCallbackResponse(false, null, null, null, 'cancelled');

        $command->setResponse($response);

        $this->assertSame($response, $command->getResponse());
    }
}
