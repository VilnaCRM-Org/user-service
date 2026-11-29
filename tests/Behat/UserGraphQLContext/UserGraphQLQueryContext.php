<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext;

use Behat\Behat\Context\Context;
use GraphQL\RequestBuilder\Argument;
use GraphQL\RequestBuilder\RootType;
use GraphQL\RequestBuilder\Type;

final class UserGraphQLQueryContext implements Context
{
    private const GRAPHQL_ID_PREFIX = '/api/users/';

    public function __construct(private UserGraphQLState $state)
    {
    }

    /**
     * @Given requesting to additionally return user's :field field
     */
    public function expectingToGetAdditionalField(string $field): void
    {
        $this->state->addResponseField($field);
    }

    /**
     * @Given requesting to return user's id and email
     */
    public function expectingToGetIdAndEmail(): void
    {
        $this->state->addResponseField('id');
        $this->state->addResponseField('email');
    }

    /**
     * @Given requesting to return user's id, email, initials and confirmed status
     */
    public function expectingToGetIdEmailInitialsAndConfirmed(): void
    {
        $this->state->addResponseField('id');
        $this->state->addResponseField('email');
        $this->state->addResponseField('initials');
        $this->state->addResponseField('confirmed');
    }

    /**
     * @Given requesting to return user's id and twoFactorEnabled
     */
    public function expectingToGetIdAndTwoFactorEnabled(): void
    {
        $this->state->addResponseField('id');
        $this->state->addResponseField('twoFactorEnabled');
    }

    /**
     * @Given requesting to return user's id and initials
     */
    public function expectingToGetIdAndInitials(): void
    {
        $this->state->addResponseField('id');
        $this->state->addResponseField('initials');
    }

    /**
     * @Given requesting to return user's id, email and initials
     */
    public function expectingToGetIdEmailAndInitials(): void
    {
        $this->expectingToGetIdAndEmail();
        $this->state->addResponseField('initials');
    }

    /**
     * @Given requesting to return user's id
     */
    public function expectingToGetId(): void
    {
        $this->state->addResponseField('id');
    }

    /**
     * @Given getting user with id :id
     */
    public function gettingUser(string $id): void
    {
        $this->state->setQueryName('user');
        $id = self::GRAPHQL_ID_PREFIX . $id;

        $query = (string) (new RootType($this->state->getQueryName()))->addArgument(
            new Argument('id', $id)
        )->addSubTypes($this->state->getResponseContent());

        $this->state->setQuery('query' . $query);
    }

    /**
     * @Given getting the current user
     */
    public function gettingCurrentUser(): void
    {
        $this->state->setQueryName('meUser');

        $query = (string) (new RootType($this->state->getQueryName()))
            ->addSubTypes($this->state->getResponseContent());

        $this->state->setQuery('query' . $query);
    }

    /**
     * @Given getting collection of users
     */
    public function gettingCollectionOfUsers(): void
    {
        $this->state->setQueryName('users');

        $query = (string) (new RootType($this->state->getQueryName()))->addArgument(
            new Argument('first', 1)
        )->addSubType((new Type('edges'))->addSubType(
            (new Type('node'))->addSubTypes($this->state->getResponseContent())
        ));

        $this->state->setQuery('query' . $query);
    }
}
