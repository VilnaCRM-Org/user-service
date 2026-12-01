<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Factory;

use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\Command\HandleOAuthCallbackDeniedCommand;
use App\OAuth\Application\Factory\OAuthCallbackCommandFactory;
use App\OAuth\Application\Factory\OAuthFlowCookieFactory;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;

final class OAuthCallbackCommandFactoryTest extends UnitTestCase
{
    public function testACallbackWithACodeBuildsTheRegularCommand(): void
    {
        $command = (new OAuthCallbackCommandFactory())->create(
            'github',
            $this->request('code=c&error=x&state=s', 'agent', '10.0.0.1'),
        );

        $this->assertInstanceOf(HandleOAuthCallbackCommand::class, $command);
        $this->assertSame('github', $command->provider);
        $this->assertSame('c', $command->code);
        $this->assertSame('s', $command->state);
        $this->assertSame('binding', $command->flowBindingToken);
        $this->assertSame('10.0.0.1', $command->ipAddress);
        $this->assertSame('agent', $command->userAgent);
    }

    public function testAMissingClientIpFallsBackToTheUnspecifiedAddress(): void
    {
        $request = $this->request('code=c&state=s', 'agent', null);
        $request->server->remove('REMOTE_ADDR');

        $command = (new OAuthCallbackCommandFactory())->create('github', $request);

        $this->assertInstanceOf(HandleOAuthCallbackCommand::class, $command);
        $this->assertSame('0.0.0.0', $command->ipAddress);
    }

    public function testAnErrorWithoutACodeBuildsTheDeniedCommand(): void
    {
        $command = (new OAuthCallbackCommandFactory())->create(
            'github',
            $this->request('error=access_denied&state=s', 'agent', '10.0.0.1'),
        );

        $this->assertInstanceOf(HandleOAuthCallbackDeniedCommand::class, $command);
        $this->assertSame('github', $command->provider);
        $this->assertSame('s', $command->state);
        $this->assertSame('binding', $command->flowBindingToken);
    }

    public function testOnlyAnAccessDeniedErrorWithoutACodeIsADenial(): void
    {
        $factory = new OAuthCallbackCommandFactory();

        $denied = 'error=access_denied';
        $this->assertTrue($factory->isProviderDenial($this->request($denied, '', null)));
        $this->assertFalse($factory->isProviderDenial(
            $this->request('code=c&' . $denied, '', null)
        ));
        $this->assertFalse($factory->isProviderDenial($this->request('error=server_error', '', null)));
        $this->assertFalse($factory->isProviderDenial($this->request('error=invalid_scope', '', null)));
        $this->assertFalse($factory->isProviderDenial($this->request('state=s', '', null)));
    }

    private function request(string $query, string $userAgent, ?string $ip): Request
    {
        return Request::create(
            'https://api.example.test/api/auth/social/github/callback?' . $query,
            'GET',
            [],
            [OAuthFlowCookieFactory::COOKIE_NAME => 'binding'],
            [],
            ['HTTP_USER_AGENT' => $userAgent, 'REMOTE_ADDR' => $ip],
        );
    }
}
