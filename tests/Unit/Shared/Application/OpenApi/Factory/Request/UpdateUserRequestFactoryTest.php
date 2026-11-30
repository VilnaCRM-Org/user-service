<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\OpenApi\Factory\Request;

use ApiPlatform\OpenApi\Model\RequestBody;
use App\Shared\Application\OpenApi\Builder\RequestBuilder;
use App\Shared\Application\OpenApi\Enum\Requirement;
use App\Shared\Application\OpenApi\Factory\Request\UpdateUserRequestFactory;
use App\Shared\Application\OpenApi\ValueObject\Parameter;
use App\Tests\Unit\UnitTestCase;

final class UpdateUserRequestFactoryTest extends UnitTestCase
{
    public function testGetRequest(): void
    {
        $requestBuilder = $this->createMock(RequestBuilder::class);

        $factory = new UpdateUserRequestFactory($requestBuilder);

        $requestBuilder->expects($this->once())
            ->method('build')
            ->with(
                $this->getParams()
            )
            ->willReturn(new RequestBody());

        $request = $factory->getRequest();

        $this->assertInstanceOf(RequestBody::class, $request);
    }

    /**
     * @return array<Parameter>
     *
     * @psalm-return list{Parameter, Parameter, Parameter, Parameter, Parameter}
     */
    private function getParams(): array
    {
        return [
            $this->getEmailParam(),
            $this->getInitialsParam(),
            $this->getOldPasswordParam(),
            $this->getNewPasswordParam(),
            $this->getTwoFactorCodeParam(),
        ];
    }

    private function getEmailParam(): Parameter
    {
        return new Parameter(
            'email',
            'string',
            'update-user@example.com',
            255,
            'email',
            Requirement::OPTIONAL
        );
    }

    private function getInitialsParam(): Parameter
    {
        return new Parameter(
            'initials',
            'string',
            'Update User',
            255,
            null,
            Requirement::OPTIONAL,
            '^(?!\d).*\S.*$'
        );
    }

    private function getOldPasswordParam(): Parameter
    {
        return new Parameter(
            'oldPassword',
            'string',
            'Password1!',
            255,
            null,
            Requirement::OPTIONAL,
            '\\S'
        );
    }

    private function getNewPasswordParam(): Parameter
    {
        return new Parameter(
            'newPassword',
            'string',
            'Password1!',
            64,
            null,
            Requirement::OPTIONAL,
            '^(?=.*[0-9])(?=.*[A-Z]).{8,64}$'
        );
    }

    private function getTwoFactorCodeParam(): Parameter
    {
        return new Parameter(
            'twoFactorCode',
            'string',
            '123456',
            32,
            null,
            Requirement::OPTIONAL
        );
    }
}
